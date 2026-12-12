"""POC-11: looks into a release APK or AAB for anything that belongs to Mate or TUMR.

usage: python poc/android-app/scripts/inspect_export.py <file> [...]
"""
import re, sys, zipfile

# whole words only: "datumreeks" (Afrikaans, in Android's date picker) contains "tumr"
OURS = re.compile(rb"com[./]tumr[./]mate|tumr-mate|TUMR|(?<![a-zA-Z])[Tt]umr(?![a-z])|10\.0\.2\.2:530|MateComponentFactory|expo-dev-launcher")

# the app ids of TUMR's samples are their own names, not something Mate put in
OWN = re.compile(rb"com[./]tumr[./](samples|calculator)|c\0o\0m\0\.\0t\0u\0m\0r\0\.\0(s\0a\0m\0p\0l\0e\0s|c\0a\0l\0c\0u\0l\0a\0t\0o\0r)")

for path in sys.argv[1:]:
    z = zipfile.ZipFile(path)
    hits = {}
    for name in z.namelist():
        data = OWN.sub(b"", z.read(name))
        # manifests and resource tables hold text in UTF-16 as well
        found = set(OURS.findall(data)) | {m.encode() for m in re.findall(OURS.pattern.decode(), data.decode("utf-16-le", "ignore"))}
        if found or re.search(r"tumr|mate-", name, re.I):
            hits[name] = sorted(x.decode() for x in found)
    size = sum(i.compress_size for i in z.infolist()) / 1e6
    print(f"{'PASS' if not hits else 'FOUND'}  {path.replace(chr(92), '/').split('/')[-1]}  {size:.1f} MB, {len(z.namelist())} files  {hits or 'nothing of Mate or TUMR'}")
