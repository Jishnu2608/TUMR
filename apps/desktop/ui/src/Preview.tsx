// Phase 4 preview window: frames from the Core's preview server drawn with WebGL2 (PRV-009),
// pointer / wheel / keyboard input sent back (PRV-010, PRV-004), toolbar (PRV-005) and device
// switcher (PRV-007). The window reports its own timing so the Core can check NFR-02a / NFR-03.
// PRV-016: the screen sits in a phone body (thin bezel, punch-hole camera) and shows an
// in-display fingerprint sensor while the lock screen or an app's biometric prompt waits for one.
import { bentScale, type Pose } from "./bent";
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ArrowLeft, Camera, FolderOpen, Gauge, House, Layers, MonitorOff, MonitorUp, Power, AppWindow, RefreshCw, RotateCwSquare, ScrollText, Square, TriangleAlert, Volume1, Volume2 } from "lucide-react";
import { call, inApp, inEditor, inTauri, setWindowTitle, widenWindow } from "./api";
import { createRenderer, FrameRenderer, percentiles, type Renderer } from "./gl";
import { Approvals, DiagnosticsPanel, RunBanner, useProblems } from "./Problems";
import { UpdateToast } from "./Update";
import { useMateAtHand } from "./MatePhone";
import { MateTab } from "./MateStart";
import { projectName } from "./names";
import { Modal, moveInside, stop, usePopup } from "./a11y";

interface Hello {
  type: "hello";
  serial: string;
  device_width: number;
  device_height: number;
  width: number;
  height: number;
  interact: boolean;
  /** USB-302: `rgb` (emulator frames) or `h264` (a phone: this window decodes). */
  codec?: string;
}

/** USB-302: `avc1.PPCCLL` from the SPS in an H.264 config packet. */
function codecFromConfig(b: Uint8Array): string {
  const hex = (v: number) => v.toString(16).padStart(2, "0");
  for (let i = 0; i + 6 < b.length; i++) {
    if (b[i] === 0 && b[i + 1] === 0 && b[i + 2] === 1 && (b[i + 3] & 0x1f) === 7) return `avc1.${hex(b[i + 4])}${hex(b[i + 5])}${hex(b[i + 6])}`;
  }
  return "avc1.42e01f";
}

/** `device.auth_state` (PRV-016). */
interface AuthState {
  locked: boolean;
  sensor_active: boolean;
  enrolled: number;
  lock_disabled?: boolean;
}

/** DEVP-02: the three ways to a device size, with what each costs (owner 2026-12-17). */
const SIZE_WAYS = [
  {
    key: "standard",
    title: "One of the six standard sizes",
    button: "Keep the standard sizes",
    pros: ["Ready in seconds after their first start", "Phone, foldable, flip and tablet hardware"],
    cons: ["Only these six sizes"],
  },
  {
    key: "fast",
    title: "Your own size, fast",
    button: "Fast own size",
    pros: ["Switching takes 1 to 2 seconds", "No extra disk space", "Your app lays itself out for exactly this size"],
    cons: ["A shape very unlike a phone looks less sharp", "The standard phone's hardware underneath"],
  },
  {
    key: "exact",
    title: "Your own size, exact",
    button: "Exact own size",
    pros: ["Every pixel of this size, sharp for tablets and wide screens too", "Your app lays itself out for exactly this size"],
    cons: [
      "Each switch to it starts its emulator fresh: about half a minute, the first time about 1.5 minutes",
      "6 GB of free disk space while it runs; about 1 GB of it stays, for all exact sizes together",
      "One exact size at a time; the standard phone's hardware otherwise",
    ],
  },
] as const;

interface Profile {
  profile: { id: string; class: string; fold?: { kind: string } | null; custom?: boolean; exact?: boolean };
  /** DEVP-01: `6.3" · 1080×2400`, from the Core's catalogue. */
  size?: string;
  /** AUD-P1-45: switching to it starts from a saved snapshot (seconds), not a first long start. */
  warm?: boolean | null;
  preparing?: boolean;
}

/** TB-79: a phone on the USB cable, as `device.list` names it (opaque id, never the serial). */
interface Phone {
  id: string;
  kind: string;
  status: string;
  model?: string;
  /** What its owner calls it. */
  name?: string;
  /** Its pairing: the same phone over its cable and over Wi-Fi has the same one. */
  pair?: string;
}

/** What to do before a phone can be used; empty when it is ready. */
const PHONE_HINT: Record<string, string> = {
  authorised: "",
  authorizing: "connecting…",
  unauthorized: "allow USB debugging on the phone",
  offline: "not answering: unlock it or plug it in again",
  detached: "plug it in again",
};
const phoneHint = (p: Phone) => PHONE_HINT[p.status] ?? "not ready";
const phoneName = (p: Phone) => p.name ?? (p.model ? `USB phone ${p.model}` : "USB phone");

const FRAME_HEADER = 21;
const fpWanted0 = (a: AuthState | null) => !!a && (a.locked || a.sensor_active);

const SPECIAL_KEYS = new Set([
  "Enter", "Backspace", "Delete", "Tab", "Escape", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight",
  "Home", "End", "PageUp", "PageDown",
]);

export function Preview() {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const rendererRef = useRef<Renderer | null>(null);
  // HW-03: shown while the preview draws without WebGL2, or while the graphics context restarts
  const [renderNote, setRenderNote] = useState("");
  const helloRef = useRef<Hello | null>(null);
  const frameSize = useRef<{ w: number; h: number }>({ w: 0, h: 0 });
  const draws = useRef<number[]>([]);
  const hops = useRef<number[]>([]);
  const frameTimes = useRef<number[]>([]);
  const framesTotal = useRef(0);
  const pending = useRef<{ data: Uint8Array; w: number; h: number } | null>(null);
  // USB-302: a phone's decoded picture (H.264 via WebCodecs, or a PNG in the fallback)
  const pendingPic = useRef<{ src: VideoFrame | ImageBitmap; w: number; h: number } | null>(null);
  const decoderRef = useRef<VideoDecoder | null>(null);
  const h264Config = useRef<Uint8Array | null>(null);
  const h264Key = useRef(false);
  const fallbackRef = useRef(false);
  // USB-306: how long the phone's picture has been (nearly) black; reported once per stretch
  const blackSince = useRef(0);
  const blackSample = useRef(0);
  const blackReported = useRef(false);
  /** TB-61: a note that ends with the next picture (why it is black, that the preview starts) */
  const blackNote = useRef("");
  const probe = useRef<HTMLCanvasElement | null>(null);
  // AUD-P1-44: the moving half of a bent foldable is a copy of that half of the screen
  const lastFrame = useRef<{ data: Uint8Array; w: number; h: number } | null>(null);
  // the two halves of a bent foldable: left/right (book) or top/bottom (flip)
  const halfARef = useRef<HTMLCanvasElement>(null);
  const halfBRef = useRef<HTMLCanvasElement>(null);
  const bentRef = useRef<"book" | "flip" | null>(null);
  const poseRef = useRef<Pose | null>(null);
  const down = useRef(new Set<number>());

  const [status, setStatus] = useState("Connecting to the Runtime Core…");
  const [device, setDevice] = useState<Hello | null>(null);
  const [profile, setProfile] = useState<string>("");
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [sizeForm, setSizeForm] = useState<{ name: string; size: string; density: string; error: string; exact: boolean } | null>(null);
  // DEVP-02: before the form, a choice with what each way costs
  const [sizeChoice, setSizeChoice] = useState(false);
  // AUD-P1-13: frames per second while the screen changes; null while it is still (the emulator
  // sends no frames then, and "0 fps" read like a broken stream)
  const [fps, setFps] = useState<number | null>(null);
  const [note, setNote] = useState("");
  const [phones, setPhones] = useState<Phone[]>([]);
  /** The emulator does not answer: the status says so until its next picture. */
  const paused = useRef(false);
  const frozen = useRef(false);
  /** TB-158: why the emulator should be restarted now, in TUMR's words. */
  const [restartNote, setRestartNote] = useState("");
  /** TB-162: the app in front of this session, and an emulator that was stopped from here. */
  const [app, setApp] = useState("");
  const [off, setOff] = useState<{ size: string; now: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const [panel, setPanel] = useState(false);
  const mateThere = useMateAtHand();
  // MATE-135: the phone's picture, or TUMR Mate
  const [tab, setTab] = useState<"screen" | "mate">("screen");
  useEffect(() => {
    // chosen in the setup, and nothing to look at yet
    Promise.all([call<{ mate?: boolean }>("settings.run_on"), call<{ session?: unknown }>("session.status")])
      .then(([on, now]) => on?.mate && !now?.session && setTab("mate"))
      .catch(() => undefined);
  }, []);
  // AUD-P2-26: "Open the Problems panel" in the setup window (a fresh request, under 30 s old)
  useEffect(() => {
    const check = () => {
      try {
        const t = Number(localStorage.getItem("tumr.openProblems") ?? 0);
        if (t && Date.now() - t < 30_000) {
          localStorage.removeItem("tumr.openProblems");
          setPanel(true);
        }
      } catch {
        /* no shared storage: the user opens the panel */
      }
    };
    check();
    const onStorage = (e: StorageEvent) => e.key === "tumr.openProblems" && check();
    window.addEventListener("storage", onStorage);
    window.addEventListener("focus", check);
    return () => {
      window.removeEventListener("storage", onStorage);
      window.removeEventListener("focus", check);
    };
  }, []);
  // AUD-P2-21: the panel sits beside the phone; the window grows by its width and gives it back
  const added = useRef(0);
  useEffect(() => {
    if (panel && added.current === 0) widenWindow(380).then((px) => (added.current = px), () => undefined);
    if (!panel && added.current > 0) {
      const px = added.current;
      added.current = 0;
      widenWindow(-px).catch(() => undefined);
    }
  }, [panel]);
  const [focus, setFocus] = useState<string | undefined>(undefined);
  const stageRef = useRef<HTMLDivElement>(null);
  const [stage, setStage] = useState({ w: 0, h: 0 });
  const [landscape, setLandscape] = useState(false);
  const [auth, setAuth] = useState<AuthState | null>(null);
  const [finger, setFinger] = useState(false);
  const problems = useProblems();
  // AUD-P1-5: "Phone — rncalc" in the taskbar, not the setup window's name
  useEffect(() => {
    let last = "";
    const tick = () =>
      call<{ session?: { app?: string | null; profile?: string; state?: string } | null; device_note?: string | null; restart_note?: string | null }>("session.status")
        .then((s) => {
          setRestartNote(s.restart_note ?? "");
          setApp(s.session?.state && !["stopped", "idle", "device_error"].includes(s.session.state) ? s.session.app ?? "" : "");
          if (s.session?.state === "running") setOff(null);
          // TB-98: the emulator is there but does not answer; ends with the next picture, or here
          if (s.device_note) {
            frozen.current = true;
            paused.current = true;
            setStatus(s.device_note);
          } else if (frozen.current) {
            frozen.current = false;
            paused.current = false;
            setStatus("");
          }
          // the device may be switched from elsewhere (CLI, agent, setup window): follow it once
          // the switch has finished, so the menus (hinge control) match the device on screen
          const p = s.session?.profile;
          if (p && s.session?.state === "running") setProfile((cur) => (cur === p ? cur : p));
          const app = s.session?.app?.split(".").pop();
          const t = app ? `Phone — ${app}` : "Phone — Toolchain Universal Mobile Runtime";
          if (t !== last) {
            last = t;
            setWindowTitle(t);
          }
        })
        .catch(() => undefined);
    tick();
    const id = window.setInterval(tick, 4000);
    return () => window.clearInterval(id);
  }, []);
  const errors = problems.filter((p) => p.severity === "error").length;

  const send = (m: unknown) => {
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(m));
    // PV-4: a key that cannot be sent says so instead of doing nothing
    else if ((m as { t?: string }).t === "key") setNote(`Not connected to the device: ${(m as { key: string }).key} was not sent.`);
  };

  /** AUD-P1-44: copies each half of the screen into the leaf of the device that carries it (left
   * and right half of a book fold, top and bottom half of a flip); right after a draw, while the
   * frame is in the canvas. The halves meet exactly at the hinge: one continuous inner display. */
  const mirrorHalf = () => {
    const c = canvasRef.current;
    const kind = bentRef.current;
    if (!c || !kind || !c.width) return;
    const cut = kind === "book" ? Math.round(c.width / 2) : Math.round(c.height / 2);
    const parts: [HTMLCanvasElement | null, number, number, number, number][] =
      kind === "book"
        ? [[halfARef.current, 0, 0, cut, c.height], [halfBRef.current, cut, 0, c.width - cut, c.height]]
        : [[halfARef.current, 0, 0, c.width, cut], [halfBRef.current, 0, cut, c.width, c.height - cut]];
    for (const [h, sx, sy, sw, sh] of parts) {
      if (!h || sw < 1 || sh < 1) continue;
      if (h.width !== sw) h.width = sw;
      if (h.height !== sh) h.height = sh;
      h.getContext("2d")?.drawImage(c, sx, sy, sw, sh, 0, 0, sw, sh);
    }
  };

  // draw the newest frame once per display refresh (frames that arrive in between are skipped)
  const raf = useRef(0);
  /** OPT-107: one drawing step for a picture that arrived; without a new one nothing runs. */
  const drawSoon = () => {
    if (!raf.current) raf.current = requestAnimationFrame(drawNewest);
  };
  const drawNewest = useCallback(() => {
    raf.current = 0;
    const pic = pendingPic.current;
    if (pic && rendererRef.current) {
      pendingPic.current = null;
      draws.current.push(rendererRef.current.drawSource(pic.src, pic.w, pic.h));
      checkBlack(pic.src);
      pic.src.close();
      if (draws.current.length > 600) draws.current.shift();
      const now = performance.now();
      frameTimes.current.push(now);
      while (frameTimes.current.length && now - frameTimes.current[0] > 3000) frameTimes.current.shift();
      framesTotal.current++;
    }
    const f = pending.current;
    const r = rendererRef.current;
    if (f && r) {
      pending.current = null;
      lastFrame.current = f;
      draws.current.push(r.draw(f.data, f.w, f.h));
      if (bentRef.current) mirrorHalf();
      if (draws.current.length > 600) draws.current.shift();
      const now = performance.now();
      frameTimes.current.push(now);
      while (frameTimes.current.length && now - frameTimes.current[0] > 3000) frameTimes.current.shift();
      framesTotal.current++;
    }
  }, []);

  const sendResize = useCallback(() => {
    const c = canvasRef.current;
    if (!c) return;
    // at most 1.5 device pixels per CSS pixel: sharp enough, and the emulator reads back far
    // fewer pixels per frame (POC-013: ~540x1200 streams fastest)
    const scale = Math.min(window.devicePixelRatio || 1, 1.5);
    c.width = Math.max(64, Math.round(c.clientWidth * scale));
    c.height = Math.max(64, Math.round(c.clientHeight * scale));
    send({ t: "resize", w: c.width, h: c.height });
  }, []);

  /** USB-306: a phone picture that stays black (secure screen, biometric prompt, DRM, screen
   * off): after 2 s ask the Core why; it answers with a note. Sampled once a second, tiny. */
  const checkBlack = (src: VideoFrame | ImageBitmap) => {
    const now = performance.now();
    if (now - blackSample.current < 1000) return;
    blackSample.current = now;
    const c = probe.current ?? (probe.current = Object.assign(document.createElement("canvas"), { width: 16, height: 32 }));
    const ctx = c.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;
    ctx.drawImage(src, 0, 0, 16, 32);
    const px = ctx.getImageData(0, 0, 16, 32).data;
    let sum = 0;
    for (let i = 0; i < px.length; i += 4) sum += px[i] + px[i + 1] + px[i + 2];
    const dark = sum / (px.length / 4) / 3 < 6;
    if (!dark) {
      blackSince.current = 0;
      blackReported.current = false;
      if (blackNote.current) {
        const old = blackNote.current;
        blackNote.current = "";
        setNote((n) => (n === old ? "" : n));
      }
      return;
    }
    if (!blackSince.current) blackSince.current = now;
  };
  /** USB-306: once a second: black for 2 s, with or without new frames (a protected screen
   * often stops the stream) → ask the Core why. */
  const askIfBlack = () => {
    if (!blackSince.current || blackReported.current) return;
    if (helloRef.current?.codec !== "h264") return;
    if (performance.now() - blackSince.current >= 2000) {
      blackReported.current = true;
      send({ t: "black" });
    }
  };

  /** USB-302 / USB-303: a phone's H.264 packet (kind 5) or fallback screenshot (kind 6). */
  const showPic = (src: VideoFrame | ImageBitmap, w: number, h: number) => {
    pendingPic.current?.src.close();
    pendingPic.current = { src, w, h };
    drawSoon();
    frameSize.current = { w, h };
    setLandscape(w > h);
  };
  const phonePacket = (buf: ArrayBuffer, kind: number) => {
    const dv = new DataView(buf);
    if (kind === 6) {
      const sentUs = Number(dv.getBigUint64(1, true));
      hops.current.push(Math.max(0, Date.now() - sentUs / 1000));
      createImageBitmap(new Blob([new Uint8Array(buf, 9)], { type: "image/png" }))
        .then((bm) => showPic(bm, bm.width, bm.height))
        .catch(() => undefined);
      return;
    }
    if (fallbackRef.current || typeof VideoDecoder === "undefined") return;
    const flags = dv.getUint8(1);
    const pts = Number(dv.getBigUint64(2, true));
    const sentUs = Number(dv.getBigUint64(10, true));
    hops.current.push(Math.max(0, Date.now() - sentUs / 1000));
    if (hops.current.length > 600) hops.current.shift();
    const payload = new Uint8Array(buf, 18);
    if (flags & 1) {
      // a config packet (start, rotation): a new decoder for it
      h264Config.current = payload.slice();
      try {
        decoderRef.current?.close();
      } catch {
        /* already closed */
      }
      const dec = new VideoDecoder({
        output: (frame) => showPic(frame, frame.displayWidth, frame.displayHeight),
        error: () => {
          h264Key.current = false;
        },
      });
      dec.configure({ codec: codecFromConfig(payload), optimizeForLatency: true, hardwareAcceleration: "prefer-hardware" });
      decoderRef.current = dec;
      h264Key.current = false;
      return;
    }
    const dec = decoderRef.current;
    if (!dec || dec.state !== "configured") return;
    const key = (flags & 2) !== 0;
    let data = payload;
    if (key && h264Config.current) {
      data = new Uint8Array(h264Config.current.length + payload.length);
      data.set(h264Config.current);
      data.set(payload, h264Config.current.length);
      h264Key.current = true;
    }
    if (!h264Key.current) return;
    try {
      dec.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp: pts, data }));
    } catch {
      h264Key.current = false;
    }
  };

  const connect = useCallback(async () => {
    try {
      const r = await call<{ url: string; profile: string | null }>("preview.open", { interact: true });
      if (r.profile) setProfile(r.profile);
      if (!r.url) {
        setStatus("Preview is only available in the desktop app.");
        return;
      }
      const ws = new WebSocket(r.url);
      ws.binaryType = "arraybuffer";
      wsRef.current = ws;
      ws.onopen = () => sendResize();
      ws.onmessage = (ev) => {
        if (typeof ev.data === "string") {
          const m = JSON.parse(ev.data);
          if (m.type === "hello") {
            helloRef.current = m;
            setDevice(m);
            setStatus("");
            paused.current = false;
            // USB-302: a phone sends H.264; without WebCodecs this window asks for screenshots
            if (m.codec === "h264" && typeof VideoDecoder === "undefined" && !fallbackRef.current) {
              fallbackRef.current = true;
              send({ t: "fallback" });
              setNote("This PC's window cannot decode video: showing screenshots (slower).");
            }
          } else if (m.type === "paused") {
            // the emulator is away (stopped, starting again): ends with the next picture
            paused.current = true;
            setStatus(m.message);
          } else if (m.type === "waiting") {
            paused.current = false;
            setDevice(null);
            setStatus("No device is running. Start one with `tumr run` or pick a device above.");
          } else if (m.type === "note") {
            setNote(m.message);
            // both end with the next picture; other notes stay until they are read
            if (blackReported.current || m.message.startsWith("Starting the phone preview")) {
              blackNote.current = m.message;
              blackSample.current = 0;
            }
          } else if (m.type === "error") {
            setStatus(`Preview error: ${m.message}`);
          }
          return;
        }
        const buf = ev.data as ArrayBuffer;
        const kind = new Uint8Array(buf, 0, 1)[0];
        if (kind === 5 || kind === 6) {
          phonePacket(buf, kind);
          return;
        }
        if (buf.byteLength < FRAME_HEADER) return;
        if (paused.current) {
          paused.current = false;
          setStatus("");
        }
        const dv = new DataView(buf);
        const w = dv.getUint32(1, true);
        const h = dv.getUint32(5, true);
        const sentUs = Number(dv.getBigUint64(13, true));
        hops.current.push(Math.max(0, Date.now() - sentUs / 1000));
        if (hops.current.length > 600) hops.current.shift();
        frameSize.current = { w, h };
        setLandscape(w > h);
        pending.current = { data: new Uint8Array(buf, FRAME_HEADER), w, h };
        drawSoon();
      };
      ws.onclose = () => {
        wsRef.current = null;
        setStatus("Reconnecting…");
        setTimeout(connect, 1000);
      };
    } catch (e) {
      setStatus(`Cannot reach the Runtime Core: ${e}`);
      setTimeout(connect, 2000);
    }
  }, [sendResize]);

  useEffect(() => {
    const c = canvasRef.current!;
    let prefer2d = false;
    try {
      prefer2d = localStorage.getItem("tumr.preview.renderer") === "2d";
    } catch {
      /* storage blocked: default renderer */
    }
    try {
      rendererRef.current = createRenderer(c, prefer2d);
    } catch (e) {
      setStatus(String(e));
      return;
    }
    // shown for a while only: it sits over the bottom of the phone screen
    let noteTimer: number | undefined;
    if (rendererRef.current.kind === "2d") {
      setRenderNote("Simple drawing (no WebGL2 on this PC): the preview works, a little slower.");
      noteTimer = window.setTimeout(() => setRenderNote((n) => (n.startsWith("Simple drawing") ? "" : n)), 8000);
    }
    // HW-03: a graphics driver reset (update, sleep, unplugged GPU) loses the WebGL context;
    // keep the canvas, wait for the browser to restore it, then draw the last frame again
    const redraw = () => {
      const r = rendererRef.current;
      const f = lastFrame.current;
      if (r && f) r.draw(f.data, f.w, f.h);
    };
    const onLost = (e: Event) => {
      e.preventDefault();
      rendererRef.current = null;
      setRenderNote("The graphics driver restarted; restoring the preview…");
    };
    const onRestored = () => {
      try {
        rendererRef.current = new FrameRenderer(c);
        setRenderNote("");
        redraw();
        drawSoon(); // a picture that came while there was nothing to draw it with
      } catch (err) {
        setRenderNote(`The preview could not restore its drawing: ${err}. Close and reopen the window.`);
      }
    };
    c.addEventListener("webglcontextlost", onLost);
    c.addEventListener("webglcontextrestored", onRestored);
    drawSoon();
    const ro = new ResizeObserver(() => sendResize());
    ro.observe(c);
    const so = new ResizeObserver(([e]) => setStage({ w: e.contentRect.width, h: e.contentRect.height }));
    if (stageRef.current) so.observe(stageRef.current);
    connect();
    call<{ profiles: Profile[] }>("device.profiles").then((v) => setProfiles(v.profiles ?? [])).catch(() => {});
    // the window's timing → Core (NFR-02a / NFR-03), and the fps badge
    const timer = setInterval(() => {
      const d = percentiles(draws.current);
      const hop = percentiles(hops.current);
      const now = performance.now();
      const recent = frameTimes.current.filter((t) => now - t <= 3000);
      const span = recent.length > 1 ? (recent[recent.length - 1] - recent[0]) / 1000 : 0;
      const f = recent.length >= 5 && span > 0.2 ? Math.min(120, (recent.length - 1) / span) : 0;
      setFps(f > 0 ? Math.round(f) : null);
      send({ t: "stats", draw_p50: d.p50, draw_p95: d.p95, hop_p95: hop.p95, fps: f, frames: framesTotal.current });
    }, 3000);
    const blackTimer = setInterval(askIfBlack, 1000);
    return () => {
      cancelAnimationFrame(raf.current);
      raf.current = 0;
      clearInterval(timer);
      clearInterval(blackTimer);
      window.clearTimeout(noteTimer);
      c.removeEventListener("webglcontextlost", onLost);
      c.removeEventListener("webglcontextrestored", onRestored);
      ro.disconnect();
      so.disconnect();
      wsRef.current?.close();
    };
  }, [connect, sendResize]);

  // PRV-016: is the lock screen up, or is an app (or Settings) waiting for a fingerprint?
  useEffect(() => {
    if (!device && inApp) {
      setAuth(null);
      return;
    }
    let busy = false;
    let seen = -1;
    let asked = 0;
    const poll = () => {
      if (busy || document.hidden) return;
      // OPT-113: a lock screen or a fingerprint question changes the picture; while it stands
      // still, one look in 10 s is enough (each look is a set of commands on the device)
      const now = performance.now();
      if (framesTotal.current === seen && now - asked < 10_000) return;
      seen = framesTotal.current;
      asked = now;
      busy = true;
      call<AuthState>("device.auth_state", {})
        .then(setAuth)
        .catch(() => setAuth(null))
        .finally(() => (busy = false));
    };
    poll();
    const t = setInterval(poll, 1000);
    return () => clearInterval(t);
  }, [device]);

  /** Space or Enter hold the finger on the sensor as long as they are down. */
  const fingerKeys = {
    tabIndex: fpWanted0(auth) ? 0 : -1,
    onKeyDown: (e: React.KeyboardEvent) => {
      if ((e.key !== " " && e.key !== "Enter") || e.repeat) return;
      e.preventDefault();
      setFinger(true);
      send({ t: "finger", down: true, id: 1 });
    },
    onKeyUp: (e: React.KeyboardEvent) => {
      if (e.key !== " " && e.key !== "Enter") return;
      setFinger(false);
      send({ t: "finger", down: false, id: 1 });
    },
  };
  const onFinger = (down: boolean) => (e: React.PointerEvent<HTMLDivElement>) => {
    e.stopPropagation();
    e.preventDefault();
    if (down) e.currentTarget.setPointerCapture(e.pointerId);
    else if (!finger) return;
    setFinger(down);
    send({ t: "finger", down, id: 1 });
  };

  /** Pointer position → device pixels (rotation-aware: frames come in the screen's orientation). */
  const toDevice = (e: { clientX: number; clientY: number }): { x: number; y: number } | null => {
    const c = canvasRef.current;
    const r = rendererRef.current;
    const hello = helloRef.current;
    const { w: fw, h: fh } = frameSize.current;
    if (!c || !r || !hello || !fw) return null;
    const rect = c.getBoundingClientRect();
    let { clientX, clientY } = e;
    // AUD-P1-44: on a bent foldable a point on a turned half is foreshortened by the cosine of its
    // turn: undo that (the perspective is weak, so this lands on the right control)
    const pose = poseRef.current;
    if (pose?.kind === "book") {
      const hx = rect.left + rect.width / 2;
      const turn = clientX < hx ? pose.a : pose.b;
      const cos = Math.cos((turn * Math.PI) / 180);
      if (cos < 0.2) return null;
      clientX = hx + (clientX - hx) / cos;
    } else if (pose?.kind === "flip") {
      const hy = rect.top + rect.height / 2;
      const turn = clientY < hy ? pose.a : pose.b;
      const cos = Math.cos((turn * Math.PI) / 180);
      if (cos < 0.2) return null;
      clientY = hy + (clientY - hy) / cos;
    }
    const px = ((clientX - rect.left) * c.width) / rect.width;
    const py = ((clientY - rect.top) * c.height) / rect.height;
    const cr = r.contentRect(fw, fh);
    const nx = (px - cr.x) / cr.w;
    const ny = (py - cr.y) / cr.h;
    if (nx < 0 || ny < 0 || nx > 1 || ny > 1) return null;
    const landscape = fw > fh;
    const portraitDevice = hello.device_width < hello.device_height;
    const [dw, dh] = landscape === !portraitDevice ? [hello.device_width, hello.device_height] : [hello.device_height, hello.device_width];
    return { x: Math.round(nx * dw), y: Math.round(ny * dh) };
  };

  const onPointer = (kind: "down" | "move" | "up") => (e: React.PointerEvent<HTMLElement>) => {
    const id = e.pointerId % 10;
    if (kind === "down") {
      e.currentTarget.setPointerCapture(e.pointerId);
      canvasRef.current?.focus();
      down.current.add(id);
    } else if (!down.current.has(id)) {
      return;
    }
    const p = toDevice(e);
    if (kind === "up") down.current.delete(id);
    if (!p) return;
    send({ t: "touch", x: p.x, y: p.y, p: kind === "up" ? 0 : 1, id });
  };

  const onWheel = (e: React.WheelEvent) => {
    send({ t: "wheel", dx: 0, dy: e.deltaY > 0 ? -120 : 120 });
  };

  const onKey = (e: React.KeyboardEvent) => {
    // Tab goes to the phone too, so another key has to lead out of the picture
    if (e.key === "F6") {
      e.preventDefault();
      const all = [...document.querySelectorAll<HTMLElement>("button:not(:disabled), select, input, [tabindex='0']")].filter((x) => x.offsetParent && x !== e.currentTarget);
      const at = all.findIndex((x) => !!(e.currentTarget.compareDocumentPosition(x) & Node.DOCUMENT_POSITION_FOLLOWING));
      return (e.shiftKey ? all[(at < 0 ? all.length : at) - 1] : all[at < 0 ? 0 : at])?.focus();
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key.length === 1) send({ t: "text", text: e.key });
    else if (SPECIAL_KEYS.has(e.key)) send({ t: "key", key: e.key, e: "press" });
    else return;
    e.preventDefault();
  };

  // TB-79: phones appear in the device menu when they are plugged in, and go when they are not.
  // Asked often instead of one long `device.wait`: this window's calls share one connection. Only
  // while a device is on screen or somebody works in this window: each question keeps TUMR's adb
  // running, and a phone it holds is not free for Android Studio (USB-D12 a).
  const onScreen = useRef(false);
  onScreen.current = !!device;
  useEffect(() => {
    let known: Map<string, string> | null = null;
    let asking = false;
    const ask = () => {
      if (asking || document.hidden || !(onScreen.current || document.hasFocus())) return;
      asking = true;
      call<{ registry?: Phone[] }>("device.list")
        .then((v) => {
          const now = (v.registry ?? []).filter((d) => d.kind !== "emulator" && d.status !== "disconnected");
          setPhones((old) => (JSON.stringify(old) === JSON.stringify(now) ? old : now));
          const news = known && now.find((p) => p.kind !== "network" && known?.get(p.id) !== p.status && ["authorised", "unauthorized"].includes(p.status));
          if (news) {
            setNote(
              news.status === "authorised"
                ? `${phoneName(news)} is connected: choose it in the device menu`
                : `${phoneName(news)} is connected: accept "Allow USB debugging?" on it`,
            );
          }
          known = new Map(now.map((p) => [p.id, p.status]));
        })
        .catch(() => undefined)
        .finally(() => (asking = false));
    };
    ask();
    const id = window.setInterval(ask, 2500);
    window.addEventListener("focus", ask);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("focus", ask);
    };
  }, []);
  /** The menu's entry for what is on screen: a phone goes by its id, an emulator by its size. */
  // TB-133: one phone can be here twice, over its cable and over Wi-Fi. The menu has those on a cable, as
  // only a cable brings the picture; a project that was opened over Wi-Fi belongs to the same entry
  const cables = phones.filter((p) => p.kind !== "network");
  const inUse = phones.find((p) => p.id === device?.serial);
  const onCable = inUse && (cables.find((p) => p.id === inUse.id) ?? cables.find((p) => (p.pair && inUse.pair ? p.pair === inUse.pair : p.model === inUse.model)));
  const chosen = profile === "phone" && onCable ? `phone:${onCable.id}` : profile;
  const noCable = profile === "phone" && !device && cables.length === 0 ? phones.find((p) => p.kind === "network") : undefined;

  const act = async (label: string, f: () => Promise<unknown>) => {
    setBusy(true);
    setNote(`${label}…`);
    try {
      const r = await f();
      setNote(typeof r === "string" ? r : `${label}: done`);
    } catch (e) {
      setNote(`${label}: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const foldable = profiles.find((p) => p.profile.id === profile)?.profile.fold;

  // AUD-P1-45: what a device switch is doing now, with the time so far
  const [switching, setSwitching] = useState<{ to: string; t0: number; cold: boolean; again?: boolean } | null>(null);
  const [switchStage, setSwitchStage] = useState("");
  useEffect(() => {
    if (!switching) {
      setSwitchStage("");
      return;
    }
    const words: Record<string, string> = {
      idle: switching.again ? "stopping it" : "stopping the previous device",
      preparing: "getting ready",
      booting: switching.cold ? "starting the emulator for the first time (about 2 minutes, once)" : "starting the emulator",
      building: "installing your app",
      launching: "starting your app",
      running: "done",
    };
    let stop = false;
    const tick = async () => {
      const s = await call<{ session?: { state?: string; profile?: string } | null }>("session.status").catch(() => null);
      const st = s?.session?.profile === switching.to ? s?.session?.state ?? "" : "idle";
      const secs = Math.round((Date.now() - switching.t0) / 1000);
      if (!stop) setSwitchStage(`${switching.again ? "Restarting" : "Switching to"} ${switching.to}: ${words[st] ?? st} · ${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`);
    };
    tick();
    const t = window.setInterval(tick, 1000);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, [switching]);
  /** TB-158: a full start of this emulator; the apps and their data stay, and the project opens again. */
  const restartEmulator = () => {
    setRestartNote("");
    setSwitching({ to: profile, t0: Date.now(), cold: false, again: true });
    act("Restarting the emulator", async () => {
      const r = await call<{ run?: { status?: string; error?: string } }>("session.start", { profile, cold: true });
      if (r.run && r.run.status !== "running") return `The emulator is fresh. Your project did not open: ${r.run.error ?? r.run.status}`;
      return r.run ? "The emulator is fresh, and your project is open again" : "The emulator is fresh";
    }).finally(() => setSwitching(null));
  };
  /** TB-162: a click for `tumr device stop`, and `--now`. */
  const stopEmulator = (now: boolean) => {
    const size = profile;
    act("Stopping the emulator", async () => {
      await call("session.stop");
      if (now) await call("device.stop", { profile: size, now });
      setApp("");
      setRestartNote("");
      setOff({ size, now });
      return now ? "The emulator ends and frees its memory" : "The emulator sleeps: start it again, and it is back in a second";
    });
  };
  const startAgain = () => {
    const size = off?.size ?? profile;
    setSwitching({ to: size, t0: Date.now(), cold: false, again: true });
    act("Starting the emulator", async () => {
      await call("session.start", { profile: size });
      setOff(null);
      return "The emulator is back. Run your project with the menu above.";
    }).finally(() => setSwitching(null));
  };
  const appDo = (what: "restart" | "clear_data" | "uninstall") =>
    act(what === "restart" ? "Starting the app again" : what === "clear_data" ? "Clearing the app's data" : "Uninstalling the app", async () => {
      if (what === "restart") await call("app.restart", { package: app });
      else if (what === "clear_data") {
        await call("app.clear_data", { package: app, confirm: true });
        await call("app.restart", { package: app });
      } else await call("app.uninstall", { package: app, confirm: true });
      return what === "restart" ? "The app started again" : what === "clear_data" ? "The app is as if newly installed" : "The app is uninstalled. Run your project to install it again.";
    });
  /** AUD-P1-45: boots each device that has no snapshot yet, one after the other, in the background. */
  const prepareOthers = async () => {
    const todo = profiles.filter((p) => p.warm === false && !p.preparing && p.profile.id !== profile).map((p) => p.profile.id);
    setNote(`Getting ${todo.join(", ")} ready in the background (about 2 minutes each); you can keep working`);
    for (const id of todo) {
      await call("device.prepare", { profile: id }).catch(() => undefined);
      for (let i = 0; i < 120; i++) {
        await new Promise((r) => setTimeout(r, 5000));
        const v = await call<{ profiles: Profile[] }>("device.profiles").catch(() => null);
        if (v) setProfiles(v.profiles ?? []);
        if (v && !v.profiles.find((p) => p.profile.id === id)?.preparing) break;
      }
    }
    setNote("The other devices are ready: switching to them takes seconds now");
  };

  // AUD-P1-40/41: the hinge as the Core reports it (also when an agent or the CLI moves it)
  const [fold, setFold] = useState<FoldInfo | null>(null);
  useEffect(() => {
    // a new device: forget the previous one's hinge (fold → flip both start at 180°)
    setFold(null);
    if (!foldable) return;
    let stop = false;
    const tick = () =>
      call<FoldInfo>("device.posture", {}).then(
        (f) =>
          !stop &&
          setFold((old) =>
            old && old.kind === f.kind && old.angle === f.angle && old.cover?.width === f.cover?.width ? old : f,
          ),
        () => undefined,
      );
    tick();
    const t = window.setInterval(tick, 2500);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, [profile, !!foldable, device?.serial]); // eslint-disable-line react-hooks/exhaustive-deps
  const setAngle = (a: number) => {
    // the halves start moving at once; the Core's answer settles posture and cover screen
    setFold((f) => (f ? { ...f, angle: a, cover: a > 30 ? null : f.cover } : f));
    act(`Hinge ${a}°`, async () => {
      const f = await call<FoldInfo>("device.posture", { angle: a });
      setFold(f);
      return f.cover ? `${f.label}: ${f.cover.label}` : f.label;
    });
  };
  // AUD-P1-44: the angle drawn, eased toward the hinge's angle
  const [shown, setShown] = useState(180);
  const shownRef = useRef(180);
  useEffect(() => {
    const target = fold?.angle ?? 180;
    const from = shownRef.current;
    if (Math.abs(from - target) < 0.1) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      shownRef.current = target;
      setShown(target);
      return;
    }
    const t0 = performance.now();
    const dur = 260 + Math.abs(target - from) * 2;
    let raf = 0;
    const step = (now: number) => {
      const k = Math.min(1, (now - t0) / dur);
      const e = k < 0.5 ? 2 * k * k : 1 - Math.pow(-2 * k + 2, 2) / 2;
      const v = from + (target - from) * e;
      shownRef.current = v;
      setShown(v);
      if (k < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [fold?.angle]);
  const kind = fold?.kind === "flip" ? "flip" : fold ? "book" : null;
  const hinge = kind && !landscape && !fold?.cover ? kind : null;
  const bent = hinge && shown < 179.5 ? hinge : null;
  bentRef.current = bent;
  // AUD-P1-44: the pose of the two leaves, from the hinge angle (0 closed … 180 flat). Both fold
  // inward (inner screens toward each other), each turning on the shared hinge edge.
  //  * book: shown as an open book standing toward the viewer: each half turns by half the fold,
  //    free edges toward the viewer, hinge at the back, so both inner halves stay in view;
  //  * flip: shown like a laptop seen from slightly above: from flat to 90° the upper half stands
  //    facing the viewer and the lower half comes toward the viewer until it lies flat (Flex
  //    mode at 90°); below 90° the lower half stays the base and the upper half leans toward it,
  //    like a lid closing. Either way both inner halves face the viewer and the angle between
  //    the halves is exactly the hinge angle (a + b = 180 − angle).
  const fold2 = 180 - shown;
  const pose: Pose | null =
    bent === "book" ? { kind: "book", a: fold2 / 2, b: fold2 / 2 } : bent === "flip" ? { kind: "flip", a: Math.max(0, fold2 - 90), b: Math.min(fold2, 90) } : null;
  poseRef.current = pose;
  // AUD-P1-44: Galaxy Z Fold7 and Z Flip7 read the fingerprint in the side key (the power button),
  // not under the display: on a foldable the in-display sensor would sit on the hinge (fold) or
  // where the real phone has none (flip). Their selfie cameras: the fold's inner one in the top
  // middle of the right half, its cover one top centre; the flip's main one top centre, and its
  // cover screen (FlexWindow) has the rear cameras beside it, no selfie hole.
  const sideKey = !!kind;
  const camera: "" | "right-half" | "none" =
    kind === "book" && !fold?.cover && !landscape ? "right-half" : kind === "flip" && fold?.cover ? "none" : "";
  const fpWanted = !!auth && (auth.locked || auth.sensor_active) && (device?.interact ?? !inApp);
  const fpTitle = auth?.enrolled
    ? "Fingerprint sensor: hold to touch it with enrolled finger 1"
    : "Fingerprint sensor. No fingerprint is enrolled yet: set a screen lock (PIN), then Settings > Security & privacy > Device unlock > Fingerprint, and hold here each time it asks";
  const keyButton = (
    <div
      className={["pv-sidekey", fpWanted && "ready", finger && "on"].filter(Boolean).join(" ")}
      role="button"
      {...fingerKeys}
      aria-label="Side key with fingerprint sensor"
      title={fpWanted ? `Side key: ${fpTitle}` : "Side key with the fingerprint sensor (as on Galaxy Z Fold and Flip): hold it when Android asks for a fingerprint"}
      onPointerDown={onFinger(true)}
      onPointerUp={onFinger(false)}
      onPointerCancel={onFinger(false)}
      onContextMenu={(e) => e.preventDefault()}
    >
      {fpWanted && (
        <span className="pv-sidekey-hint" aria-hidden="true">
          <FingerprintGlyph />
        </span>
      )}
    </div>
  );
  useEffect(() => {
    // the half that turns needs a picture before the next frame arrives (the screen may be still)
    const r = rendererRef.current;
    const f = lastFrame.current;
    if (bent && r && f) {
      r.draw(f.data, f.w, f.h);
      mirrorHalf();
    }
  }, [bent]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="pv" role="main">
      <h1 className="sr-only">Your app on the phone</h1>
      {/* MATE-135: from Mate's first release on */}
      {mateThere && (
        <div className="pv-tabs" role="tablist" aria-label="Where your app shows" onKeyDown={moveInside}>
          <button type="button" role="tab" id="pv-tab-screen" aria-selected={tab === "screen"} aria-controls="pv-screen" tabIndex={tab === "screen" ? 0 : -1} className={tab === "screen" ? "on" : ""} onClick={() => setTab("screen")}>
            {profile === "phone" ? "Phone screen" : "Emulator"}
          </button>
          <button type="button" role="tab" id="pv-tab-mate" aria-selected={tab === "mate"} aria-controls={tab === "mate" ? "pv-mate" : undefined} tabIndex={tab === "mate" ? 0 : -1} className={tab === "mate" ? "on" : ""} onClick={() => setTab("mate")}>
            TUMR Mate <span className="muted">on your phone</span>
          </button>
        </div>
      )}
      <div className="pv-bar" hidden={tab === "mate"}>
        <select
          className="pv-select pv-sizes"
          value={chosen}
          disabled={busy}
          title="Device"
          onChange={(e) => {
            const id = e.target.value;
            if (id === "__prepare") {
              e.target.value = profile;
              prepareOthers();
              return;
            }
            if (id === "__custom") {
              // DEVP-02: a size of the user's own; first what each way costs
              e.target.value = profile;
              setSizeChoice(true);
              return;
            }
            const phone = phones.find((p) => `phone:${p.id}` === id);
            if (phone) {
              // the running project follows to the phone
              setProfile("phone");
              setSwitching({ to: phoneName(phone), t0: Date.now(), cold: false });
              act(`Switching to ${phoneName(phone)}`, () => call("session.start", { device: phone.id })).finally(() => setSwitching(null));
              return;
            }
            const cold = profiles.find((p) => p.profile.id === id)?.warm === false;
            setProfile(id);
            setSwitching({ to: id, t0: Date.now(), cold });
            act(`Switching to ${id}`, () => call("session.start", { profile: id })).finally(() => setSwitching(null));
          }}
        >
          {/* TB-55: a USB phone has no size here; without its own entry the menu showed the first
              size ("compact") as if it were the device on screen */}
          {cables.length > 0 && (
            <optgroup label="Phone on the USB cable">
              {cables.map((p) => (
                <option key={p.id} value={`phone:${p.id}`} disabled={!!phoneHint(p)}>
                  {phoneName(p) + (phoneHint(p) ? ` (${phoneHint(p)})` : "")}
                </option>
              ))}
            </optgroup>
          )}
          {chosen === profile && !profiles.some((p) => p.profile.id === profile) && (
            <option value={profile}>{profile === "phone" ? (noCable ? `${phoneName(noCable)} (Wi-Fi)` : "Phone") : "device…"}</option>
          )}
          <optgroup label={profile === "phone" ? "Switch to an emulator" : "Emulator"}>
          {profiles.map((p) => (
            <option key={p.profile.id} value={p.profile.id}>
              {/* DEVP-01: the size in one aligned column (fixed-width font, names padded) */}
              {p.profile.id.padEnd(Math.max(9, ...profiles.map((x) => x.profile.id.length + 1)), "\u00a0")}
              {p.size ?? ""}
              {p.preparing ? " (getting ready…)" : p.warm === false && p.profile.id !== profile ? " (first start about 2 min)" : ""}
            </option>
          ))}
          </optgroup>
          {profiles.some((p) => p.warm === false && !p.preparing && p.profile.id !== profile) && (
            <option value="__prepare">Get the other devices ready in the background…</option>
          )}
          <option value="__custom">Your own size…</option>
        </select>
        {/* UI-005: phone keys | device | app | tools, each with a recognisable icon */}
        <span className="pv-group" role="group" aria-label="Phone keys">
          <IconButton label="Back" disabled={!device} onClick={() => send({ t: "key", key: "GoBack" })}><ArrowLeft /></IconButton>
          <IconButton label="Home" disabled={!device} onClick={() => send({ t: "key", key: "GoHome" })}><House /></IconButton>
          <IconButton label="Recent apps" disabled={!device} onClick={() => send({ t: "key", key: "AppSwitch" })}><Layers /></IconButton>
          {/* USB-304: the phone's side keys */}
          <IconButton label="Volume down" disabled={!device} onClick={() => send({ t: "key", key: "AudioVolumeDown" })}><Volume1 /></IconButton>
          <IconButton label="Volume up" disabled={!device} onClick={() => send({ t: "key", key: "AudioVolumeUp" })}><Volume2 /></IconButton>
          <IconButton label="Power (screen on / off)" disabled={!device} onClick={() => send({ t: "key", key: "Power" })}><Power /></IconButton>
        </span>
        <span className="pv-group" role="group" aria-label="Device">
          <IconButton
            label={device?.codec === "h264" ? "Rotate: turn the phone itself (auto-rotate on)" : "Rotate the phone"}
            disabled={busy || device?.codec === "h264"}
            onClick={() => act("Rotate", () => call("device.rotate", {}))}
          ><RotateCwSquare /></IconButton>
        {foldable && <HingeMenu fold={fold} disabled={busy} onAngle={setAngle} />}
          <IconButton label="Screenshot" disabled={busy} onClick={() => act("Screenshot", async () => {
            const r = await call<{ path: string }>("device.screenshot", { any_app: true }) /* TB-21: the person pressed it and sees the whole screen anyway */;
            return `Saved ${r.path}`;
          })}><Camera /></IconButton>
          {profile !== "phone" && (
            <IconButton
              label="Restart the emulator: for a black or frozen screen. About half a minute; your apps and their data stay"
              disabled={busy || !profile}
              onClick={restartEmulator}
            ><MonitorUp /></IconButton>
          )}
          {profile !== "phone" && (device || !inApp) && <StopEmulator disabled={busy || !profile} onStop={stopEmulator} />}
        </span>
        <span className="pv-group" role="group" aria-label="App">
          <IconButton
            label="Reload the app (apply saved changes)"
            disabled={busy}
            onClick={() =>
              act("Reload", async () => {
                // PV-1: Kotlin/Java has no hot reload: rebuild instead of answering "unsupported"
                let r = await call<any>("project.reload", { kind: "hot" });
                if (r?.status === "unsupported") r = await call<any>("project.reload", { kind: "full" });
                return r?.status === "reloaded" ? `Reloaded (${r.kind}) in ${(r.ms / 1000).toFixed(1)} s` : `Reload: ${r?.error ?? r?.message ?? r?.status ?? "no answer"}`;
              })
            }
          ><RefreshCw /></IconButton>
          {/* UI-006: stop the running app and its build tools; the emulator stays on */}
          <IconButton
            className="pv-stop"
            label={device?.codec === "h264" ? "Stop the app (the phone stays on)" : "Stop the app (the emulator stays on)"}
            disabled={busy}
            onClick={() =>
              act("Stop", async () => {
                const r = await call<{ stopped: { package?: string } | null }>("project.stop", {});
                return r.stopped ? `Stopped ${r.stopped.package ?? "the app"}. Run it again with tumr run.` : "Nothing was running.";
              })
            }
          >
            <Square />
          </IconButton>
          {ownApp(app) && <AppMenu app={app} disabled={busy} onDo={appDo} />}
        </span>
        {inTauri && <ProjectMenu disabled={busy} onRun={(path, name) => act(`Running ${name}`, async () => {
          const r = await call<{ status: string; package?: string; error?: string }>("project.run", { path, watch: true });
          return r.status === "running" ? `Running ${r.package ?? name}` : `${name}: ${r.error ?? r.status}`;
        })} />}
        <span className="pv-group" role="group" aria-label="Tools">
          <IconButton label="Latency self-test" disabled={busy} onClick={() => act("Self-test", async () => {
            const r = await call<any>("preview.selftest", { taps: 20 });
            const v = r.verdict;
            return `touch→visible p50 ${v.nfr_02b.p50_ms} / p95 ${v.nfr_02b.p95_ms} ms · ${v.nfr_03.fps} fps · ours ${v.nfr_02a.pipeline_p95_ms} ms${v.host_overloaded ? " · host overloaded" : ""}`;
          })}><Gauge /></IconButton>
          <IconButton
            className={errors ? "pv-problems has" : "pv-problems"}
            label={errors ? `${errors} problem${errors === 1 ? "" : "s"} — open problems and logs` : "Problems and logs of the current run"}
            pressed={panel}
            onClick={() => setPanel(!panel)}
          >
            {errors ? <TriangleAlert /> : <ScrollText />}
            {errors > 0 && <span className="pv-count">{errors}</span>}
          </IconButton>
        </span>
        <span className="pv-fps" title="Frames drawn per second while the screen changes; the emulator sends nothing while it is still">
          {device ? (fps === null ? "still" : `${fps} fps`) : ""}
        </span>
      </div>
      {sizeForm && (
        // DEVP-02: a size of the user's own, shown on the standard emulator (fast)
        <form
          className="pv-sizeform"
          onSubmit={(e) => {
            e.preventDefault();
            const m = sizeForm.size.match(/^\s*(\d+)\s*[x×X]\s*(\d+)\s*$/);
            if (!m) {
              setSizeForm({ ...sizeForm, error: "Width x height in pixels, for example 1080x2340" });
              return;
            }
            const params = { name: sizeForm.name.trim(), width: Number(m[1]), height: Number(m[2]), density: Number(sizeForm.density), exact: sizeForm.exact };
            call<{ id: string }>("device.size_add", params)
              .then(async (r) => {
                const v = await call<{ profiles: Profile[] }>("device.profiles").catch(() => null);
                if (v) setProfiles(v.profiles ?? []);
                setSizeForm(null);
                setProfile(r.id);
                setSwitching({ to: r.id, t0: Date.now(), cold: params.exact });
                act(`Switching to ${r.id}`, () => call("session.start", { profile: r.id })).finally(() => setSwitching(null));
              })
              .catch((err) => setSizeForm({ ...sizeForm, error: String(err?.message ?? err) }));
          }}
        >
          <span className="pv-sizeform-title">Your own size ({sizeForm.exact ? "exact" : "fast"})</span>
          <label>Name <input value={sizeForm.name} onChange={(e) => setSizeForm({ ...sizeForm, name: e.target.value })} placeholder="nba-test" required /></label>
          <label>Pixels <input value={sizeForm.size} onChange={(e) => setSizeForm({ ...sizeForm, size: e.target.value })} placeholder="1080x2340" required /></label>
          <label>Density <input value={sizeForm.density} onChange={(e) => setSizeForm({ ...sizeForm, density: e.target.value })} inputMode="numeric" required /> dpi</label>
          <button type="submit">Add and switch</button>
          <button type="button" onClick={() => setSizeForm(null)}>Cancel</button>
          <span className="pv-sizeform-note">
            {sizeForm.exact
              ? "Exact: an emulator of its own with exactly this screen; each switch to it starts it fresh (about half a minute)."
              : "Fast: shown on the standard emulator, switching takes seconds."}
          </span>
          {sizeForm.error && <span className="pv-sizeform-error" role="alert">{sizeForm.error}</span>}
        </form>
      )}
      {profile.startsWith("custom-") && !sizeForm && (
        <div className="pv-sizeform">
          <span className="pv-sizeform-note">Your own size {profile.slice(7)}</span>
          <button
            type="button"
            onClick={() =>
              act("Removing the size", async () => {
                await call("device.size_remove", { name: profile.slice(7) });
                const v = await call<{ profiles: Profile[] }>("device.profiles").catch(() => null);
                if (v) setProfiles(v.profiles ?? []);
                setProfile("standard");
                await call("session.start", { profile: "standard" });
              })
            }
          >
            Remove this size
          </button>
        </div>
      )}
      {sizeChoice &&
        createPortal(
          <Modal title="Which device size?" className="pv-sizepick" onClose={() => setSizeChoice(false)}>
              {SIZE_WAYS.map((w) => (
                <section key={w.key} className="pv-sizeway">
                  <h4>{w.title}</h4>
                  <p className="small">Good:</p>
                  <ul className="small">{w.pros.map((x) => <li key={x}>{x}</li>)}</ul>
                  <p className="small">Keep in mind:</p>
                  <ul className="small">{w.cons.map((x) => <li key={x}>{x}</li>)}</ul>
                  <button
                    className={w.key === "standard" ? "primary" : "secondary"}
                    data-first={w.key === "standard" ? "" : undefined}
                    onClick={() => {
                      setSizeChoice(false);
                      if (w.key !== "standard") setSizeForm({ name: "", size: "", density: "420", error: "", exact: w.key === "exact" });
                    }}
                  >
                    {w.button}
                  </button>
                </section>
              ))}
              <div className="row">
                <button className="secondary" onClick={() => setSizeChoice(false)}>Back</button>
              </div>
          </Modal>,
          document.body,
        )}
      <Approvals />
      <RunBanner
        problems={problems}
        onOpen={(fp) => {
          setFocus(fp);
          setPanel(true);
        }}
      />
      <div className="pv-main">
      {/* over the picture, which stays connected behind it */}
      {tab === "mate" && (
        <div id="pv-mate" role="tabpanel" aria-labelledby="pv-tab-mate" className="pv-mate">
          <MateTab onOpened={() => setTab("screen")} />
        </div>
      )}
      <div className={tab === "mate" ? "pv-stage behind" : "pv-stage"} id="pv-screen" ref={stageRef}>
        <div
          className={["pv-phone", landscape && "land", bent && `bent ${bent}`, fold?.cover && "cover", kind && `foldable ${kind}`].filter(Boolean).join(" ")}
          style={phoneStyle(stage, device, landscape, pose)}
          onPointerDown={onPointer("down")}
          onPointerMove={onPointer("move")}
          onPointerUp={onPointer("up")}
          onPointerCancel={onPointer("up")}
          onWheel={onWheel}
          title={fold?.cover ? `${fold.label}: ${fold.cover.label}` : undefined}
        >
          <canvas
            ref={canvasRef}
            className="pv-canvas"
            tabIndex={0}
            role="application"
            aria-label="The phone's screen. What you type goes to the phone, Tab too. F6 leaves it."
            onKeyDown={onKey}
            onContextMenu={(e) => e.preventDefault()}
          />
          {pose && (
            <>
              <div
                className={`pv-leaf ${pose.kind} a`}
                style={{ transform: pose.kind === "book" ? `rotateY(${pose.a}deg)` : `rotateX(${-pose.a}deg)` }}
                aria-hidden="true"
              >
                <canvas ref={halfARef} className="pv-half" />
                <div className="pv-back" />
                {pose.kind === "flip" && <div className="pv-camera" aria-hidden="true" />}
                {pose.kind === "flip" && sideKey && keyButton}
              </div>
              <div
                className={`pv-leaf ${pose.kind} b`}
                style={{ transform: pose.kind === "book" ? `rotateY(${-pose.b}deg)` : `rotateX(${pose.b}deg)` }}
                aria-hidden="true"
              >
                <canvas ref={halfBRef} className="pv-half" />
                <div className="pv-back" />
                {pose.kind === "book" && <div className="pv-camera" aria-hidden="true" />}
                {pose.kind === "book" && sideKey && keyButton}
              </div>
            </>
          )}
          {/* the selfie camera of the screen in front (foldables: where the real phone has it) */}
          {!bent && camera !== "none" && <div className={`pv-camera ${camera}`} aria-hidden="true" />}
          {!sideKey && fpWanted && (
            <div
              className={finger ? "pv-fp on" : "pv-fp"}
              role="button"
              {...fingerKeys}
              aria-label="Fingerprint sensor"
              title={fpTitle}
              onPointerDown={onFinger(true)}
              onPointerUp={onFinger(false)}
              onPointerCancel={onFinger(false)}
              onContextMenu={(e) => e.preventDefault()}
            >
              <FingerprintGlyph />
            </div>
          )}
          {sideKey && !bent && keyButton}
          {(status || switchStage || noCable) && <div className="pv-overlay">{switchStage || (noCable ? `Plug ${phoneName(noCable)} in to see its screen here. Your project runs on it by Wi-Fi all the same.` : status)}</div>}
          {restartNote && !switching && !noCable && profile !== "phone" && (
            <div className="pv-restart" role="alert">
              <span>{restartNote}</span>
              <button type="button" disabled={busy || !profile} onClick={restartEmulator}>Restart the emulator</button>
            </div>
          )}
          {off && !switching && (
            <div className="pv-restart" role="status">
              <span>{off.now ? "The emulator is stopped." : "The emulator sleeps for a while and is back in a second."}</span>
              <button type="button" disabled={busy} onClick={startAgain}>Start it again</button>
            </div>
          )}
          {renderNote && !status && !switchStage && (
            <div className="pv-render-note" role="status">
              {renderNote}
            </div>
          )}
        </div>
      </div>
      {panel && (
        <DiagnosticsPanel
          problems={problems}
          focus={focus}
          onClose={() => {
            setPanel(false);
            setFocus(undefined);
          }}
        />
      )}
      </div>
      {note && <div className="pv-note" onClick={() => setNote("")}>{note}</div>}
      {/* UPD-004: the update offer reaches people who live in the phone window too */}
      <UpdateToast compact />
    </div>
  );
}

/**
 * Phone body size for the stage: the screen keeps the device's aspect (so the frame fills the
 * canvas), a thin bezel around it, corner radii that follow the screen size. CSS variables drive
 * the camera hole and the sensor so they scale with the phone.
 */
function phoneStyle(stage: { w: number; h: number }, device: Hello | null, landscape: boolean, pose: Pose | null): React.CSSProperties {
  const short = device ? Math.min(device.device_width, device.device_height) : 1080;
  const long = device ? Math.max(device.device_width, device.device_height) : 2400;
  const [aw, ah] = landscape ? [long, short] : [short, long];
  const margin = 14;
  // AUD-P3-36: the *screen* has the device's shape and the bezel goes around it. Giving the whole
  // frame the device's shape made the screen inside 2 % taller than the device (309 x 701 for a
  // 1080 x 2400 phone), and the picture sat in it with black bars.
  const room = { w: Math.max(40, stage.w - 2 * margin), h: Math.max(40, stage.h - 2 * margin) };
  const b = Math.max(4, Math.min(9, Math.round(Math.min(room.w, room.h) * 0.02)));
  let sw = Math.max(20, room.w - 2 * b);
  let sh = (sw * ah) / aw;
  if (sh > room.h - 2 * b) {
    sh = Math.max(20, room.h - 2 * b);
    sw = (sh * aw) / ah;
  }
  sw = Math.round(sw);
  sh = Math.round(sh);
  // TB-136: a bent foldable is drawn larger than flat; it is scaled down by just that much. Only
  // the drawing: another layout size would ask the Core for a new stream at every step of the turn
  const k = bentScale(sw + 2 * b, sh + 2 * b, room, pose);
  const screenShort = Math.min(sw, sh);
  const radius = Math.round(screenShort * 0.085);
  return {
    width: sw + 2 * b,
    height: sh + 2 * b,
    transform: k < 1 ? `scale(${k})` : undefined,
    padding: b,
    borderRadius: radius + b,
    ["--screen-r" as string]: `${radius}px`,
    ["--bz" as string]: `${b}px`,
    ["--outer-r" as string]: `${radius + b}px`,
    ["--short" as string]: `${screenShort}px`,
  };
}

/** The in-display sensor's mark: ridges drawn as nested arcs (own artwork). */
function FingerprintGlyph() {
  const ridges = [
    "M12 4.2c-3.9 0-7 2.6-7.6 6.2",
    "M19.6 10.4C19 6.8 15.9 4.2 12 4.2",
    "M7.4 18.6c-.9-1.5-1.4-3.2-1.4-5 0-3.3 2.7-6 6-6s6 2.7 6 6v.6",
    "M10 20.4c-1.3-1.9-2-4.1-2-6.8 0-2.2 1.8-4 4-4s4 1.8 4 4c0 1-.8 1.8-1.8 1.8",
    "M12.9 20.8c-1.8-1.9-2.9-4.4-2.9-7.2 0-1.1.9-2 2-2s2 .9 2 2c0 2.4 1.5 4.4 3.6 5.2",
    "M15.8 19.8c-1.9-1.4-3.8-3.4-3.8-6.2",
    "M18 16.4c.4-1 .4-2 .4-2.8",
  ];
  return (
    <svg viewBox="0 0 24 24" className="pv-fp-glyph" aria-hidden="true">
      {ridges.map((d) => (
        <path key={d} d={d} fill="none" stroke="currentColor" strokeWidth="1.15" strokeLinecap="round" />
      ))}
    </svg>
  );
}

/** A toolbar button: an icon with its name as tooltip and accessible label. */
/** The hinge of a foldable, as `device.posture` reports it. */
type FoldInfo = {
  kind: "book" | "flip";
  angle: number;
  posture: string;
  label: string;
  steps: number[];
  cover: { width: number; height: number; label: string } | null;
};

/** What Android calls each step (its ranges: up to 30° closed, up to 150° half open). */
const STEP_NAMES: Record<number, string> = { 0: "closed", 30: "closed", 60: "half open", 90: "half open", 120: "half open", 180: "open flat" };

/** AUD-P1-40/41: the hinge control: the posture in words, angle steps and a slider. */
/** TB-162: a menu under a button of the bar. */
function BarMenu({ label, icon, disabled, children }: { label: string; icon: ReactNode; disabled: boolean; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = usePopup(open, () => setOpen(false));
  const menu = useRef<HTMLDivElement>(null);
  // never over the edge of the window
  const [left, setLeft] = useState(0);
  useLayoutEffect(() => {
    if (!open) return;
    const from = box.current!.getBoundingClientRect().left;
    setLeft(Math.max(6 - from, Math.min(0, window.innerWidth - 8 - from - menu.current!.offsetWidth)));
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <span className="pv-projects" ref={box}>
      <IconButton label={label} disabled={disabled} pressed={open} onClick={() => setOpen(!open)}>{icon}</IconButton>
      {open && <div ref={menu} style={{ left }} className="pv-menu pv-does" role="menu" aria-label={label} onKeyDown={(e) => moveInside(e, "walk")}>{children(() => setOpen(false))}</div>}
    </span>
  );
}

function StopEmulator({ disabled, onStop }: { disabled: boolean; onStop: (now: boolean) => void }) {
  return (
    <BarMenu label="Stop the emulator" icon={<MonitorOff />} disabled={disabled}>
      {(close) => (
        <>
          <button role="menuitem" onClick={() => { close(); onStop(false); }}><b>Stop it</b><span>Back in a second within 15 minutes</span></button>
          <button role="menuitem" onClick={() => { close(); onStop(true); }}><b>Stop and free its memory</b><span>About 5 GB</span></button>
        </>
      )}
    </BarMenu>
  );
}

/** A web project's app is Chrome, and a project in TUMR Mate runs inside Mate: neither is the person's own,
 *  and clearing or uninstalling it would take far more than the project. */
const ownApp = (pkg: string) => !!pkg && !/^(com\.android\.|com\.google\.|com\.tumr\.mate|host\.exp\.)/.test(pkg);

const APP_ASKS = {
  clear_data: { title: "Clear the app's data?", text: "Everything the app saved on this phone goes: accounts, settings and files. This cannot be taken back. Your project on the PC stays.", yes: "Clear its data" },
  uninstall: { title: "Uninstall the app?", text: "The app and everything it saved on this phone go. This cannot be taken back. Your project on the PC stays, and the next run installs the app again.", yes: "Uninstall" },
} as const;

function AppMenu({ app, disabled, onDo }: { app: string; disabled: boolean; onDo: (what: "restart" | "clear_data" | "uninstall") => void }) {
  const [ask, setAsk] = useState<keyof typeof APP_ASKS | null>(null);
  return (
    <>
      <BarMenu label={inEditor ? "Start the app again" : "Start the app fresh, clear its data or uninstall it"} icon={<AppWindow />} disabled={disabled}>
        {(close) => (
          <>
            <button role="menuitem" onClick={() => { close(); onDo("restart"); }}><b>Start it again</b><span>Its data stays</span></button>
            {/* in VS Code's panel nothing that deletes is offered (apps/cli/src/rpc_cmd.rs) */}
            {!inEditor && <button role="menuitem" onClick={() => { close(); setAsk("clear_data"); }}><b>Clear its data…</b><span>As if newly installed</span></button>}
            {!inEditor && <button role="menuitem" onClick={() => { close(); setAsk("uninstall"); }}><b>Uninstall it…</b><span>From this phone</span></button>}
          </>
        )}
      </BarMenu>
      {ask && createPortal(
        <Modal title={APP_ASKS[ask].title} onClose={() => setAsk(null)}>
          <p>{APP_ASKS[ask].text}</p>
          <p className="folder-line"><code>{app}</code></p>
          <div className="row">
            <span />
            <span>
              <button className="secondary" data-first onClick={() => setAsk(null)}>Keep it</button>{" "}
              <button className="secondary danger" onClick={() => { setAsk(null); onDo(ask); }}>{APP_ASKS[ask].yes}</button>
            </span>
          </div>
        </Modal>,
        document.body,
      )}
    </>
  );
}

function HingeMenu({ fold, disabled, onAngle }: { fold: FoldInfo | null; disabled: boolean; onAngle: (a: number) => void }) {
  const [open, setOpen] = useState(false);
  const [drag, setDrag] = useState<number | null>(null);
  const box = usePopup(open, () => setOpen(false));
  const angle = fold?.angle ?? 180;
  const steps = fold?.steps?.length ? fold.steps : [0, 30, 60, 90, 120, 180];
  return (
    <span className="pv-projects pv-hinge-menu" ref={box}>
      <button
        className={open ? "pv-hinge-btn on" : "pv-hinge-btn"}
        disabled={disabled || !fold}
        title="Fold or unfold: set the hinge angle"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {fold ? fold.label : "Hinge…"}
      </button>
      {open && fold && (
        <div className="pv-menu pv-hinge-pop" role="group" aria-label="Hinge" onMouseLeave={() => setOpen(false)}>
          <div className="pv-hinge-steps" role="radiogroup" aria-label="Angle" onKeyDown={(e) => moveInside(e, "walk")}>
            {steps.map((a) => (
              <button
                key={a}
                role="radio"
                aria-checked={Math.round(angle) === a}
                tabIndex={stop(Math.round(angle) === a, a === steps[0], !steps.includes(Math.round(angle)))}
                className={Math.round(angle) === a ? "on" : ""}
                onClick={() => {
                  setOpen(false);
                  onAngle(a);
                }}
              >
                <strong>{a}°</strong>
                <span>{STEP_NAMES[a] ?? (a <= 30 ? "closed" : a <= 150 ? "half open" : "open")}</span>
              </button>
            ))}
          </div>
          <label className="pv-hinge-slider">
            <span>Any angle: {drag ?? Math.round(angle)}°</span>
            <input
              type="range"
              min={0}
              max={180}
              step={1}
              value={drag ?? Math.round(angle)}
              onChange={(e) => setDrag(Number(e.target.value))}
              onPointerUp={() => {
                if (drag !== null) onAngle(drag);
                setDrag(null);
              }}
              onKeyUp={() => {
                if (drag !== null) onAngle(drag);
                setDrag(null);
              }}
            />
          </label>
          {fold.cover && <p className="pv-menu-empty">On the {fold.cover.label} ({fold.cover.width} × {fold.cover.height})</p>}
        </div>
      )}
    </span>
  );
}

/** AUD-P3-37: switch the running project from the phone window (recent projects, one click). */
function ProjectMenu({ disabled, onRun }: { disabled: boolean; onRun: (path: string, name: string) => void }) {
  const [open, setOpen] = useState(false);
  const [list, setList] = useState<{ path: string; adapter: string; exists: boolean }[]>([]);
  const [current, setCurrent] = useState<string | null>(null);
  const box = usePopup(open, () => setOpen(false));
  const name = projectName;
  const load = () =>
    call<{ recent: { path: string; adapter: string; exists: boolean }[]; run: { project: string } | null }>("home.summary")
      .then((h) => {
        setList(h.recent.slice(0, 8));
        setCurrent(h.run?.project ?? null);
      })
      .catch(() => setList([]));
  return (
    <span className="pv-projects" ref={box}>
      <IconButton label="Switch project: run another recent project on this phone" disabled={disabled} pressed={open} onClick={() => { if (!open) load(); setOpen(!open); }}>
        <FolderOpen />
      </IconButton>
      {open && (
        <div className="pv-menu" role="menu" aria-label="Recent projects" onMouseLeave={() => setOpen(false)} onKeyDown={(e) => moveInside(e, "walk")}>
          {list.length === 0 && <div className="pv-menu-empty">No recent projects yet.</div>}
          {list.map((r) => (
            <button
              key={r.path}
              role="menuitem"
              className={r.path === current ? "on" : ""}
              disabled={!r.exists || r.path === current}
              title={r.exists ? r.path : `${r.path} (folder not found)`}
              onClick={() => {
                setOpen(false);
                onRun(r.path, name(r.path));
              }}
            >
              <strong>{name(r.path)}</strong> <span>{r.path === current ? "running" : FRAMEWORK_SHORT[r.adapter] ?? r.adapter}</span>
            </button>
          ))}
        </div>
      )}
    </span>
  );
}
const FRAMEWORK_SHORT: Record<string, string> = { "gradle-android": "Kotlin / Java", flutter: "Flutter", "react-native": "React Native" };

function IconButton({
  label,
  onClick,
  disabled,
  className,
  pressed,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  className?: string;
  pressed?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      className={className ? `pv-icon ${className}` : "pv-icon"}
      title={label}
      aria-label={label}
      aria-pressed={pressed}
      disabled={disabled}
      onClick={onClick}
    >
      {children}
    </button>
  );
}
