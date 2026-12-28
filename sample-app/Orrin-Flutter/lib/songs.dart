import 'dart:ui';

/// The colours a cover gives to the whole player.
class Mood {
  const Mood({required this.ground, required this.ink, required this.accent, required this.second, required this.third});

  final Color ground;
  final Color ink;
  final Color accent;
  final Color second;
  final Color third;

  /// The front plate: the ground with a lot of light on it.
  Color get plate => Color.lerp(ground, const Color(0xFFFFFFFF), 0.62)!;

  /// The side of a key, in the shade.
  Color get edge => Color.lerp(ground, ink, 0.42)!;

  static Mood lerp(Mood a, Mood b, double t) => Mood(
    ground: Color.lerp(a.ground, b.ground, t)!,
    ink: Color.lerp(a.ink, b.ink, t)!,
    accent: Color.lerp(a.accent, b.accent, t)!,
    second: Color.lerp(a.second, b.second, t)!,
    third: Color.lerp(a.third, b.third, t)!,
  );
}

enum Cover { arches, moon, beat }

class Song {
  const Song({
    required this.title,
    required this.by,
    required this.year,
    required this.file,
    required this.length,
    required this.cover,
    required this.mood,
    required this.wave,
  });

  final String title;
  final String by;
  final String year;
  final String file;
  final Duration length;
  final Cover cover;
  final Mood mood;

  /// How loud each 96th of the recording is, one sign each from 0 to z.
  final String wave;

  List<double> get levels => [for (final c in wave.codeUnits) (c < 58 ? c - 48 : c - 87) / 35];
}

/// Three recordings that are free for everybody (public domain or CC0); README.md says where they come from.
const songs = [
  Song(
    title: 'Maple Leaf Rag',
    by: 'Scott Joplin, piano roll',
    year: '1916',
    file: 'assets/music/maple.m4a',
    length: Duration(seconds: 130),
    cover: Cover.arches,
    mood: Mood(ground: Color(0xFFF7D98F), ink: Color(0xFF3A1D14), accent: Color(0xFFCF3F27), second: Color(0xFFF0A02E), third: Color(0xFF2C6E5A)),
    wave: 'urtrqvspnpxurqyqprqomszulrttsstsqvrwustqznuxqqossppntomkyqvtrstrrrzsopqqspmnportyrrsxrrqryrsprp1',
  ),
  Song(
    title: 'Gymnopédie No. 1',
    by: 'Erik Satie, played by Robin Alciatore',
    year: '1888',
    file: 'assets/music/gymnopedie.m4a',
    length: Duration(milliseconds: 183600),
    cover: Cover.moon,
    mood: Mood(ground: Color(0xFFBFE0DA), ink: Color(0xFF10333C), accent: Color(0xFF17717B), second: Color(0xFFF3C75A), third: Color(0xFFE8805F)),
    wave: '0mniflnvrsjckhdfonortorijdwzzvitxwkefysisujgmd8e9gcfdnjicdhgljpqsleamgbfwnnciwslfaqtzuxpkli9i841',
  ),
  Song(
    title: 'Technomania 101',
    by: 'fupi, europop',
    year: '2024',
    file: 'assets/music/technomania.m4a',
    length: Duration(milliseconds: 130300),
    cover: Cover.beat,
    mood: Mood(ground: Color(0xFFDCCDF4), ink: Color(0xFF26144A), accent: Color(0xFFCF1F72), second: Color(0xFFFFB52E), third: Color(0xFF008C9E)),
    wave: 'hjvyvxuuttututtutsstrrtsssrsssrrrrrrqrrrnlrrrrqqrqrqqqsrqqqqlssstrsssqssssrrsrzzyzyyyzyxxzxynb10',
  ),
];

String timeText(Duration d) => '${d.inMinutes}:${(d.inSeconds % 60).toString().padLeft(2, '0')}';
