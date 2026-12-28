import 'package:flutter/foundation.dart';
import 'package:video_player/video_player.dart';

import 'songs.dart';

/// One recording that can be heard. The tests use a silent one.
abstract class Sound extends ChangeNotifier {
  Future<void> open();
  Future<void> play();
  Future<void> pause();
  Future<void> seek(Duration to);
  Duration get position;
  bool get finished;
  String? get error;
}

/// Flutter's own video player plays sound files as well, and TUMR Mate has it inside.
class AssetSound extends Sound {
  AssetSound(String asset) : _c = VideoPlayerController.asset(asset) {
    _c.addListener(notifyListeners);
  }

  final VideoPlayerController _c;

  @override
  Future<void> open() => _c.initialize();
  @override
  Future<void> play() => _c.play();
  @override
  Future<void> pause() => _c.pause();
  @override
  Future<void> seek(Duration to) => _c.seekTo(to);
  @override
  Duration get position => _c.value.position;
  @override
  bool get finished => _c.value.isCompleted;
  @override
  String? get error => _c.value.errorDescription;

  @override
  void dispose() {
    _c.removeListener(notifyListeners);
    _c.dispose();
    super.dispose();
  }
}

class Player extends ChangeNotifier {
  Player([this._make = AssetSound.new]);

  final Sound Function(String file) _make;
  Sound? _sound;
  bool _ready = false;

  int index = 0;
  bool playing = false;
  String? error;

  /// The place in the song, four times a second: only the waveform follows it.
  final ValueNotifier<Duration> place = ValueNotifier(Duration.zero);

  /// Called at the end of a song: the page turns, and with it the song.
  VoidCallback? onFinished;

  Song get song => songs[index];

  Duration get position {
    final p = _ready ? _sound!.position : Duration.zero;
    return p > song.length ? song.length : p;
  }

  double get share => place.value.inMilliseconds / song.length.inMilliseconds;

  Future<void> open(int i) async {
    _sound?.removeListener(_heard);
    _sound?.dispose();
    index = i;
    error = null;
    _ready = false;
    place.value = Duration.zero;
    final sound = _sound = _make(songs[i].file);
    notifyListeners();
    try {
      await sound.open();
      if (_sound != sound) return; // another song was chosen meanwhile
      _ready = true;
      sound.addListener(_heard);
      if (playing) await sound.play();
    } on Object catch (e) {
      if (_sound != sound) return;
      playing = false;
      error = 'This song does not play here: $e';
    }
    notifyListeners();
  }

  void toggle() {
    playing = !playing;
    if (_ready) playing ? _sound!.play() : _sound!.pause();
    notifyListeners();
  }

  void seek(double share) {
    if (!_ready) return;
    final to = song.length * share.clamp(0.0, 0.995);
    _sound!.seek(to);
    place.value = to;
  }

  void _heard() {
    final s = _sound;
    if (s == null) return;
    if (s.error != null) {
      error = 'This song does not play here: ${s.error}';
      playing = false;
      notifyListeners();
    } else if (s.finished && playing) {
      s.removeListener(_heard);
      onFinished?.call();
    } else if ((position - place.value).inMilliseconds.abs() >= 250) {
      place.value = position;
    }
  }

  @override
  void dispose() {
    _sound?.removeListener(_heard);
    _sound?.dispose();
    place.dispose();
    super.dispose();
  }
}
