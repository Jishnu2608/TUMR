import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import 'songs.dart';

const paper = Color(0xFFFFF8E7);
const narrow = 'sans-serif-condensed';

/// A printed record sleeve, drawn once: flat colours, simple shapes, a printer's dots.
class Sleeve extends StatelessWidget {
  const Sleeve(this.song, {super.key});

  final Song song;

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(3),
        boxShadow: [BoxShadow(color: song.mood.ink.withValues(alpha: 0.28), blurRadius: 14, offset: const Offset(0, 9))],
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(3),
        child: CustomPaint(painter: _Print(song), size: Size.infinite),
      ),
    ),
  );
}

class _Print extends CustomPainter {
  _Print(this.song);

  final Song song;

  @override
  void paint(Canvas canvas, Size size) {
    final w = size.width;
    final m = song.mood;
    switch (song.cover) {
      case Cover.arches:
        _arches(canvas, w, m);
        _title(canvas, w, m.ink, Offset(w * 0.06, w * 0.045));
      case Cover.moon:
        _moon(canvas, w, m);
        _title(canvas, w, m.ink, Offset(w * 0.06, w * 0.045));
      case Cover.beat:
        _beat(canvas, w, m);
        _title(canvas, w, m.ink, Offset(w * 0.06, w * 0.045));
    }
    // worn edges of the cardboard
    canvas.drawRect(
      Rect.fromLTWH(1, 1, w - 2, size.height - 2),
      Paint()
        ..color = Colors.white.withValues(alpha: 0.35)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5,
    );
  }

  void _title(Canvas canvas, double w, Color color, Offset at) {
    final t = TextPainter(
      text: TextSpan(
        text: song.title,
        style: TextStyle(fontFamily: narrow, fontWeight: FontWeight.w700, fontSize: w * 0.095, height: 1.05, color: color),
      ),
      textDirection: TextDirection.ltr,
    )..layout(maxWidth: w * 0.88);
    t.paint(canvas, at);
    t.dispose();
  }

  void _dots(Canvas canvas, Rect area, Color color, double step) {
    final p = Paint()..color = color;
    var odd = false;
    for (var y = area.top; y < area.bottom; y += step, odd = !odd) {
      final r = step * 0.46 * (y - area.top) / area.height;
      for (var x = area.left + (odd ? step / 2 : 0); x < area.right; x += step) {
        canvas.drawCircle(Offset(x, y), r, p);
      }
    }
  }

  void _arches(Canvas canvas, double w, Mood m) {
    canvas.drawRect(Rect.fromLTWH(0, 0, w, w), Paint()..color = paper);
    _dots(canvas, Rect.fromLTWH(0, w * 0.2, w, w * 0.6), m.second.withValues(alpha: 0.55), w * 0.032);
    final colors = [m.accent, m.second, m.ink, m.third, paper, m.accent];
    final foot = w * 0.80;
    for (var i = 0; i < colors.length; i++) {
      final r = w * (0.45 - i * 0.07);
      canvas.drawPath(
        Path()
          ..addArc(Rect.fromCircle(center: Offset(w / 2, w * 0.66), radius: r), pi, pi)
          ..lineTo(w / 2 + r, foot)
          ..lineTo(w / 2 - r, foot)
          ..close(),
        Paint()..color = colors[i],
      );
    }
    // the piano below
    canvas.drawRect(Rect.fromLTWH(0, foot, w, w - foot), Paint()..color = paper);
    final key = w / 14;
    final line = Paint()
      ..color = m.ink
      ..strokeWidth = w * 0.006;
    canvas.drawLine(Offset(0, foot), Offset(w, foot), line);
    for (var i = 1; i < 14; i++) {
      canvas.drawLine(Offset(i * key, foot), Offset(i * key, w), line);
      if (!const [3, 0].contains(i % 7)) {
        canvas.drawRect(Rect.fromLTWH(i * key - key * 0.3, foot, key * 0.6, w * 0.115), Paint()..color = m.ink);
      }
    }
  }

  void _moon(Canvas canvas, double w, Mood m) {
    canvas.drawRect(Rect.fromLTWH(0, 0, w, w), Paint()..color = Color.lerp(m.ground, paper, 0.45)!);
    canvas.drawCircle(Offset(w * 0.60, w * 0.46), w * 0.27, Paint()..color = m.second);
    canvas.drawCircle(
      Offset(w * 0.38, w * 0.52),
      w * 0.21,
      Paint()
        ..color = m.third
        ..blendMode = BlendMode.multiply,
    );
    canvas.drawCircle(
      Offset(w * 0.52, w * 0.64),
      w * 0.15,
      Paint()
        ..color = m.accent
        ..blendMode = BlendMode.multiply,
    );
    // still water: the bars get thinner with the distance
    var y = w * 0.70;
    for (var i = 0; i < 6; i++) {
      final h = w * (0.010 + i * 0.008);
      canvas.drawRect(Rect.fromLTWH(0, y, w, h), Paint()..color = i.isEven ? m.accent : m.ink);
      y += h + w * 0.022;
    }
    _dots(canvas, Rect.fromLTWH(0, w * 0.2, w, w * 0.5), m.accent.withValues(alpha: 0.16), w * 0.03);
  }

  /// The lights of an old equaliser in front of a setting sun.
  void _beat(Canvas canvas, double w, Mood m) {
    canvas.drawRect(Rect.fromLTWH(0, 0, w, w), Paint()..color = paper);
    _dots(canvas, Rect.fromLTWH(0, w * 0.2, w, w * 0.5), m.accent.withValues(alpha: 0.30), w * 0.032);
    canvas.drawCircle(Offset(w / 2, w * 0.52), w * 0.31, Paint()..color = m.second);
    for (var i = 0; i < 4; i++) {
      canvas.drawRect(Rect.fromLTWH(0, w * (0.48 + i * 0.06), w, w * (0.008 + i * 0.006)), Paint()..color = paper);
    }
    const heights = [3, 5, 4, 7, 9, 6, 8, 5, 7, 4, 2];
    final step = w / heights.length;
    final row = w * 0.066;
    for (var x = 0; x < heights.length; x++) {
      for (var y = 0; y < heights[x]; y++) {
        final color = y < 3 ? m.third : (y < 6 ? m.ink : m.accent);
        canvas.drawRect(Rect.fromLTWH(x * step + step * 0.09, w - (y + 1) * row, step * 0.82, row * 0.76), Paint()..color = color);
      }
    }
  }

  @override
  bool shouldRepaint(_Print old) => old.song != song;
}

/// The record itself: grooves and label. It is drawn once and then only turned.
class Vinyl extends StatelessWidget {
  const Vinyl(this.song, {required this.turns, super.key});

  final Song song;
  final ValueListenable<double> turns;

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.expand,
    children: [
      ValueListenableBuilder(
        valueListenable: turns,
        builder: (_, t, child) => Transform.rotate(angle: t * 2 * pi, child: child),
        child: RepaintBoundary(child: CustomPaint(painter: _Record(song.mood))),
      ),
      // the light stays where the lamp is
      IgnorePointer(
        child: RepaintBoundary(child: CustomPaint(painter: _Shine())),
      ),
    ],
  );
}

class _Record extends CustomPainter {
  _Record(this.m);

  final Mood m;

  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final r = size.width / 2;
    canvas.drawCircle(c, r, Paint()..color = const Color(0xFF1C1A1B));
    final groove = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 0.7
      ..color = const Color(0xFF3A3738);
    for (var i = 0; i < 16; i++) {
      canvas.drawCircle(c, r * (0.48 + i * 0.030), groove);
    }
    canvas.drawCircle(c, r * 0.42, Paint()..color = m.accent);
    canvas.drawArc(Rect.fromCircle(center: c, radius: r * 0.42), 0, pi, true, Paint()..color = m.second);
    canvas.drawRect(Rect.fromCenter(center: c, width: r * 0.82, height: r * 0.07), Paint()..color = paper);
    canvas.drawCircle(c, r * 0.045, Paint()..color = m.ground);
  }

  @override
  bool shouldRepaint(_Record old) => old.m != m;
}

class _Shine extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final c = size.center(Offset.zero);
    final p = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = size.width * 0.27;
    for (final a in const [-0.95, 2.19]) {
      for (var i = 0; i < 4; i++) {
        canvas.drawArc(
          Rect.fromCircle(center: c, radius: size.width * 0.335),
          a + i * 0.05,
          0.42 - i * 0.10,
          false,
          p..color = Colors.white.withValues(alpha: 0.05),
        );
      }
    }
  }

  @override
  bool shouldRepaint(_Shine old) => false;
}
