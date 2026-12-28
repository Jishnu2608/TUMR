import 'dart:async';
import 'dart:math' show max, min;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'covers.dart';
import 'player.dart';
import 'songs.dart';

void main() => runApp(const OrrinApp());

class OrrinApp extends StatelessWidget {
  const OrrinApp({super.key, this.player});

  /// The tests bring a silent one.
  final Player? player;

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Orrin',
    debugShowCheckedModeBanner: false,
    home: PlayerScreen(player: player),
  );
}

class PlayerScreen extends StatefulWidget {
  const PlayerScreen({super.key, this.player});

  final Player? player;

  @override
  State<PlayerScreen> createState() => _PlayerScreenState();
}

class _PlayerScreenState extends State<PlayerScreen> with WidgetsBindingObserver {
  late final Player _player = widget.player ?? Player();
  final _pages = PageController();
  final _turns = ValueNotifier<double>(0);
  Timer? _motor;
  int? _going; // the page a tap leads to: the ones between are only passed

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _player.addListener(_run);
    _player.onFinished = () => _go((_player.index + 1) % songs.length);
    unawaited(_player.open(0));
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _motor?.cancel();
    _player.removeListener(_run);
    if (widget.player == null) _player.dispose();
    _pages.dispose();
    _turns.dispose();
    super.dispose();
  }

  bool _seen = true;

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _seen = state == AppLifecycleState.resumed;
    if (state == AppLifecycleState.paused && _player.playing) _player.toggle();
    _run();
  }

  /// 33⅓ turns a minute, twenty pictures a second; nothing is drawn while the music rests.
  void _run() {
    final on = _player.playing && _seen;
    if (on && _motor == null) {
      _motor = Timer.periodic(const Duration(milliseconds: 50), (_) => _turns.value = (_turns.value + 0.0278) % 1);
    } else if (!on) {
      _motor?.cancel();
      _motor = null;
    }
  }

  void _go(int page) {
    _going = page;
    unawaited(_pages.animateToPage(page, duration: const Duration(milliseconds: 520), curve: Curves.easeInOutCubic));
  }

  void _turned(int page) {
    if (_going != null && page != _going) return;
    _going = null;
    if (page != _player.index) unawaited(_player.open(page));
  }

  void _back() {
    // like on a deck: first to the start of the song, then to the one before
    if (_player.position > const Duration(seconds: 3) || _player.index == 0) {
      _player.seek(0);
    } else {
      _go(_player.index - 1);
    }
  }

  void _choose(int i) {
    if (!_player.playing) _player.toggle();
    if (i != _player.index) _go(i);
  }

  Mood _mood() {
    if (!_pages.hasClients || !_pages.position.haveDimensions) return songs[_player.index].mood;
    final p = (_pages.page ?? 0).clamp(0.0, songs.length - 1.0);
    final a = p.floor();
    return Mood.lerp(songs[a].mood, songs[p.ceil()].mood, p - a);
  }

  @override
  Widget build(BuildContext context) {
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: SystemUiOverlayStyle.dark.copyWith(statusBarColor: Colors.transparent, systemNavigationBarColor: Colors.transparent),
      child: AnimatedBuilder(
        animation: Listenable.merge([_pages, _player]),
        child: _covers(),
        builder: (context, covers) {
          final m = _mood();
          return Scaffold(
            backgroundColor: m.ground,
            body: SafeArea(
              minimum: const EdgeInsets.only(bottom: 12),
              child: LayoutBuilder(
                builder: (context, box) {
                  final controls = _controls(m);
                  if (box.maxWidth > box.maxHeight) {
                    return Row(
                      children: [
                        Expanded(child: covers!),
                        Expanded(
                          child: SingleChildScrollView(
                            padding: const EdgeInsets.fromLTRB(4, 12, 20, 12),
                            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: controls),
                          ),
                        ),
                      ],
                    );
                  }
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      _Badge(m),
                      Expanded(child: covers!),
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 20),
                        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: controls),
                      ),
                    ],
                  );
                },
              ),
            ),
          );
        },
      ),
    );
  }

  Widget _covers() => PageView.builder(
    controller: _pages,
    itemCount: songs.length,
    onPageChanged: _turned,
    itemBuilder: (context, i) => LayoutBuilder(
      builder: (context, box) {
        final side = max(0.0, min(box.maxWidth * 0.70, box.maxHeight - 36));
        final disc = side * 0.94;
        return Center(
          child: SizedBox(
            width: side * 1.32,
            height: side,
            child: ListenableBuilder(
              listenable: _player,
              builder: (context, sleeve) {
                final out = _player.playing && _player.index == i;
                return Stack(
                  clipBehavior: Clip.none,
                  children: [
                    AnimatedPositioned(
                      duration: const Duration(milliseconds: 650),
                      curve: Curves.easeOutCubic,
                      left: out ? side * 1.32 - disc : side * 0.19,
                      top: side * 0.03,
                      width: disc,
                      height: disc,
                      child: Vinyl(songs[i], turns: _turns),
                    ),
                    AnimatedPositioned(
                      duration: const Duration(milliseconds: 650),
                      curve: Curves.easeOutCubic,
                      left: out ? 0 : side * 0.16,
                      top: 0,
                      width: side,
                      height: side,
                      child: Semantics(image: true, label: 'Cover of ${songs[i].title}', child: sleeve),
                    ),
                  ],
                );
              },
              child: Sleeve(songs[i]),
            ),
          ),
        );
      },
    ),
  );

  List<Widget> _controls(Mood m) {
    final song = _player.song;
    return [
      Text(
        song.title,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(fontFamily: narrow, fontWeight: FontWeight.w700, fontSize: 34, height: 1.1, color: m.ink),
      ),
      Text(
        _player.error ?? '${song.by}, ${song.year}',
        maxLines: _player.error == null ? 1 : 3,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(fontSize: 14.5, color: m.ink.withValues(alpha: 0.82)),
      ),
      const SizedBox(height: 14),
      ValueListenableBuilder(
        valueListenable: _player.place,
        builder: (_, _, _) => RepaintBoundary(
          child: WaveStrip(player: _player, mood: m),
        ),
      ),
      const SizedBox(height: 14),
      Deck(mood: m, playing: _player.playing, onBack: _back, onPlay: _player.toggle, onNext: () => _go((_player.index + 1) % songs.length)),
      const SizedBox(height: 16),
      for (var i = 0; i < songs.length; i++) Spine(song: songs[i], mood: m, chosen: i == _player.index, onTap: () => _choose(i)),
    ];
  }
}

/// The name plate of the machine.
class _Badge extends StatelessWidget {
  const _Badge(this.m);

  final Mood m;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(20, 10, 20, 0),
    child: Row(
      children: [
        Text(
          'Orrin',
          style: TextStyle(fontFamily: narrow, fontWeight: FontWeight.w700, fontSize: 24, height: 1, color: m.ink),
        ),
        const SizedBox(width: 12),
        for (final c in [m.accent, m.second, m.third]) Expanded(child: Container(height: 7, color: c)),
      ],
    ),
  );
}

/// The real loudness of the recording, printed on a paper strip. Pull anywhere to move the needle.
class WaveStrip extends StatefulWidget {
  const WaveStrip({required this.player, required this.mood, super.key});

  final Player player;
  final Mood mood;

  @override
  State<WaveStrip> createState() => _WaveStripState();
}

class _WaveStripState extends State<WaveStrip> {
  double? _pulled;

  @override
  Widget build(BuildContext context) {
    final song = widget.player.song;
    final share = _pulled ?? widget.player.share;
    final m = widget.mood;
    final small = TextStyle(fontFamily: narrow, fontSize: 14, color: m.ink, fontFeatures: const [FontFeature.tabularFigures()]);
    return LayoutBuilder(
      builder: (context, box) {
        void pull(double x) => setState(() => _pulled = (x / box.maxWidth).clamp(0.0, 1.0));
        String say(double s) => '${timeText(song.length * s.clamp(0.0, 1.0))} of ${timeText(song.length)}';
        void drop() {
          if (_pulled != null) widget.player.seek(_pulled!);
          setState(() => _pulled = null);
        }

        return Semantics(
          slider: true,
          label: 'Position',
          value: say(share),
          increasedValue: say(share + 0.05),
          decreasedValue: say(share - 0.05),
          onIncrease: () => widget.player.seek(share + 0.05),
          onDecrease: () => widget.player.seek(share - 0.05),
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTapDown: (d) => pull(d.localPosition.dx),
            onTapUp: (_) => drop(),
            onHorizontalDragStart: (d) => pull(d.localPosition.dx),
            onHorizontalDragUpdate: (d) => pull(d.localPosition.dx),
            onHorizontalDragEnd: (_) => drop(),
            onHorizontalDragCancel: () => setState(() => _pulled = null),
            child: ExcludeSemantics(
              child: Column(
                children: [
                  SizedBox(
                    height: 68,
                    width: double.infinity,
                    child: CustomPaint(painter: _Wave(song.levels, share, m)),
                  ),
                  const SizedBox(height: 5),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      Text(timeText(song.length * share), style: small),
                      Text(timeText(song.length), style: small),
                    ],
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

class _Wave extends CustomPainter {
  _Wave(this.levels, this.share, this.m);

  final List<double> levels;
  final double share;
  final Mood m;

  @override
  void paint(Canvas canvas, Size size) {
    final area = Offset.zero & size;
    canvas.drawRRect(RRect.fromRectAndRadius(area, const Radius.circular(4)), Paint()..color = m.plate);
    final rule = Paint()
      ..color = m.accent.withValues(alpha: 0.22)
      ..strokeWidth = 1;
    for (var i = 1; i < 4; i++) {
      canvas.drawLine(Offset(0, size.height * i / 4), Offset(size.width, size.height * i / 4), rule);
    }
    final step = size.width / levels.length;
    final played = Paint()..color = m.accent;
    final ahead = Paint()..color = m.ink.withValues(alpha: 0.42);
    for (var i = 0; i < levels.length; i++) {
      final h = 3 + (size.height - 16) * levels[i];
      canvas.drawRect(
        Rect.fromCenter(center: Offset((i + 0.5) * step, size.height / 2), width: step * 0.62, height: h),
        (i + 0.5) / levels.length <= share ? played : ahead,
      );
    }
    final x = (size.width * share).clamp(1.5, size.width - 1.5);
    canvas.drawRect(Rect.fromLTWH(x - 1.25, -4, 2.5, size.height + 8), Paint()..color = m.ink);
    canvas.drawCircle(Offset(x, -4), 5, Paint()..color = m.ink);
  }

  @override
  bool shouldRepaint(_Wave old) => old.share != share || old.m.ground != m.ground || old.levels.length != levels.length || old.m != m;
}

/// The keys of a tape deck: they go down under the finger, and Play stays down.
class Deck extends StatelessWidget {
  const Deck({required this.mood, required this.playing, required this.onBack, required this.onPlay, required this.onNext, super.key});

  final Mood mood;
  final bool playing;
  final VoidCallback onBack;
  final VoidCallback onPlay;
  final VoidCallback onNext;

  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.all(5),
    decoration: BoxDecoration(color: mood.ink, borderRadius: BorderRadius.circular(8)),
    child: Row(
      children: [
        Expanded(
          flex: 3,
          child: DeckKey(label: 'Back', icon: Icons.fast_rewind, face: mood.plate, sign: mood.ink, edge: mood.edge, onTap: onBack),
        ),
        const SizedBox(width: 4),
        Expanded(
          flex: 5,
          child: DeckKey(
            label: playing ? 'Pause' : 'Play',
            icon: playing ? Icons.pause : Icons.play_arrow,
            face: mood.accent,
            sign: Colors.white,
            edge: Color.lerp(mood.accent, Colors.black, 0.35)!,
            down: playing,
            onTap: onPlay,
          ),
        ),
        const SizedBox(width: 4),
        Expanded(
          flex: 3,
          child: DeckKey(label: 'Next', icon: Icons.fast_forward, face: mood.plate, sign: mood.ink, edge: mood.edge, onTap: onNext),
        ),
      ],
    ),
  );
}

class DeckKey extends StatefulWidget {
  const DeckKey({
    required this.label,
    required this.icon,
    required this.face,
    required this.sign,
    required this.edge,
    required this.onTap,
    this.down = false,
    super.key,
  });

  final String label;
  final IconData icon;
  final Color face;
  final Color sign;
  final Color edge;
  final bool down;
  final VoidCallback onTap;

  @override
  State<DeckKey> createState() => _DeckKeyState();
}

class _DeckKeyState extends State<DeckKey> {
  bool _finger = false;

  @override
  Widget build(BuildContext context) {
    final depth = _finger ? 8.0 : (widget.down ? 5.0 : 0.0);
    return Semantics(
      button: true,
      label: widget.label,
      onTap: widget.onTap,
      excludeSemantics: true,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTapDown: (_) {
          unawaited(HapticFeedback.lightImpact());
          setState(() => _finger = true);
        },
        onTapUp: (_) => setState(() => _finger = false),
        onTapCancel: () => setState(() => _finger = false),
        onTap: widget.onTap,
        child: SizedBox(
          height: 66,
          child: Stack(
            children: [
              Positioned.fill(
                child: DecoratedBox(
                  decoration: BoxDecoration(color: widget.edge, borderRadius: BorderRadius.circular(4)),
                ),
              ),
              AnimatedPositioned(
                duration: const Duration(milliseconds: 90),
                left: 0,
                right: 0,
                top: depth,
                height: 57,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: widget.face,
                    borderRadius: BorderRadius.circular(4),
                    border: Border(top: BorderSide(color: Colors.white.withValues(alpha: 0.55), width: 1.5)),
                  ),
                  child: Icon(widget.icon, size: 34, color: widget.sign),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The back of a sleeve on the shelf.
class Spine extends StatelessWidget {
  const Spine({required this.song, required this.mood, required this.chosen, required this.onTap, super.key});

  final Song song;
  final Mood mood;
  final bool chosen;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final text = TextStyle(
      fontFamily: narrow,
      fontWeight: FontWeight.w700,
      fontSize: 17,
      color: chosen ? mood.plate : mood.ink,
      fontFeatures: const [FontFeature.tabularFigures()],
    );
    return Semantics(
      button: true,
      selected: chosen,
      label: 'Play ${song.title}',
      onTap: onTap,
      excludeSemantics: true,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 2),
          child: Container(
            height: 44,
            color: chosen ? mood.ink : mood.plate,
            child: Row(
              children: [
                for (final c in [song.mood.accent, song.mood.second, song.mood.third]) Container(width: 9, color: c),
                const SizedBox(width: 13),
                Expanded(
                  child: Text(song.title, maxLines: 1, overflow: TextOverflow.ellipsis, style: text),
                ),
                Text(timeText(song.length), style: text),
                const SizedBox(width: 14),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
