import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:orrin/main.dart';
import 'package:orrin/player.dart';
import 'package:orrin/songs.dart';

class SilentSound extends Sound {
  SilentSound(this.file);

  final String file;
  bool on = false;

  @override
  Duration position = Duration.zero;
  @override
  bool finished = false;
  @override
  String? error;

  @override
  Future<void> open() async {
    if (file.isEmpty) throw StateError('no such file');
  }

  @override
  Future<void> play() async => on = true;
  @override
  Future<void> pause() async => on = false;
  @override
  Future<void> seek(Duration to) async => position = to;

  void end() {
    finished = true;
    notifyListeners();
  }
}

void main() {
  test('every song is there, with 96 levels', () {
    for (final s in songs) {
      expect(File(s.file).existsSync(), isTrue, reason: s.file);
      expect(s.levels, hasLength(96));
      expect(s.levels.every((l) => l >= 0 && l <= 1), isTrue);
    }
  });

  test('times read like on a record', () {
    expect(timeText(const Duration(seconds: 130)), '2:10');
    expect(timeText(const Duration(milliseconds: 3900)), '0:03');
  });

  test('a new song plays on when the last one played', () async {
    final made = <SilentSound>[];
    final p = Player((f) {
      made.add(SilentSound(f));
      return made.last;
    });
    await p.open(0);
    expect(made.last.on, isFalse);
    p.toggle();
    expect(made.last.on, isTrue);
    await p.open(2);
    expect(p.song.title, 'Technomania 101');
    expect(made.last.on, isTrue);
    p.seek(0.5);
    expect(p.share, closeTo(0.5, 0.001));
  });

  test('the end of a song is told once', () async {
    late SilentSound sound;
    final p = Player((f) => sound = SilentSound(f));
    var ends = 0;
    p.onFinished = () => ends++;
    await p.open(0);
    p.toggle();
    sound
      ..end()
      ..end();
    expect(ends, 1);
  });

  testWidgets('Next turns the page, and the song', (tester) async {
    final p = Player(SilentSound.new);
    await tester.pumpWidget(OrrinApp(player: p));
    await tester.pump();
    expect(p.index, 0);
    await tester.tap(find.bySemanticsLabel('Next'));
    await tester.pumpAndSettle();
    expect(p.index, 1);
    expect(find.text('Gymnopédie No. 1'), findsWidgets);
    expect(find.bySemanticsLabel('Play'), findsOneWidget);
  });
}
