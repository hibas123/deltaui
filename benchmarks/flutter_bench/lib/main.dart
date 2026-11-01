import 'dart:io' show Platform, exit;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import 'page.dart';

/// `--dart-define=BENCH=true`: the live data starts on, the page scrolls by itself on every
/// frame (a second down, a second up) and one line of frame statistics is printed per second.
const bool bench = bool.fromEnvironment('BENCH');

/// How long the benchmark runs before the app exits (not on the web, where the driver ends it).
const int benchSeconds = int.fromEnvironment('BENCH_SECONDS', defaultValue: 14);

/// Whether the live data starts on. Off measures what a frame costs without the ticks, so the cost
/// of a frame and of a tick can be told apart. Web: `?live=0`; desktop: `FLUTTER_BENCH_LIVE=0`;
/// otherwise `--dart-define=LIVE=false`.
bool liveStart() {
  if (!bench) return false;
  if (kIsWeb) return Uri.base.queryParameters['live'] != '0';
  final env = Platform.environment['FLUTTER_BENCH_LIVE'];
  if (env != null) return env != '0';
  return const bool.fromEnvironment('LIVE', defaultValue: true);
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  if (bench) FrameStats.start();
  runApp(const BenchApp());
}

class BenchApp extends StatefulWidget {
  const BenchApp({super.key});

  @override
  State<BenchApp> createState() => _BenchAppState();
}

class _BenchAppState extends State<BenchApp> {
  final scroll = ScrollController();
  int frame = 0;

  @override
  void initState() {
    super.initState();
    if (bench) {
      SchedulerBinding.instance.scheduleFrameCallback(_benchFrame);
      if (!kIsWeb) {
        Future.delayed(const Duration(seconds: benchSeconds), () {
          debugPrint('flutterbench: done');
          exit(0);
        });
      }
    }
  }

  /// Scrolls the page and asks for the next frame, whatever else happens: like the forced
  /// redraws of the Rust benchmark, the frame rate is then the limit of the content (or of
  /// the display).
  void _benchFrame(Duration _) {
    SchedulerBinding.instance.scheduleFrameCallback(_benchFrame);
    if (scroll.hasClients && scroll.position.hasContentDimensions) {
      final down = (frame ~/ 120).isEven;
      final next = scroll.offset + (down ? 24.0 : -24.0);
      scroll.jumpTo(next.clamp(0.0, scroll.position.maxScrollExtent));
    }
    frame++;
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Flutter benchmark',
      debugShowCheckedModeBanner: false,
      theme: ThemeData(useMaterial3: true, colorSchemeSeed: Colors.blue),
      home: Scaffold(
        body: SafeArea(child: BenchPage(scroll: scroll, liveOnStart: liveStart())),
      ),
    );
  }
}

/// Prints, once per second: frames, the time the UI thread (build, layout, paint) and the raster
/// thread took per frame, and the gaps between frames.
class FrameStats {
  static final _build = <double>[];
  static final _raster = <double>[];
  static final _total = <double>[];
  static int _lastVsync = 0;
  static final _gaps = <double>[];
  static final _clock = Stopwatch();

  static void start() {
    _clock.start();
    final view = ui.PlatformDispatcher.instance.views.first;
    final size = view.physicalSize / view.devicePixelRatio;
    debugPrint('flutterbench: window ${size.width.round()} x ${size.height.round()} logical, '
        'scale ${view.devicePixelRatio}');
    SchedulerBinding.instance.addTimingsCallback(_onTimings);
  }

  static double _ms(Duration d) => d.inMicroseconds / 1000;

  static void _onTimings(List<ui.FrameTiming> timings) {
    for (final t in timings) {
      _build.add(_ms(t.buildDuration));
      _raster.add(_ms(t.rasterDuration));
      _total.add(_ms(t.totalSpan));
      final vsync = t.timestampInMicroseconds(ui.FramePhase.vsyncStart);
      if (_lastVsync != 0) _gaps.add((vsync - _lastVsync) / 1000);
      _lastVsync = vsync;
    }
    if (_clock.elapsedMilliseconds < 1000 || _build.isEmpty) return;
    double avg(List<double> v) => v.isEmpty ? 0 : v.reduce((a, b) => a + b) / v.length;
    final gaps = _gaps.isEmpty ? [0.0] : _gaps;
    final sorted = [..._total]..sort();
    double p(double q) => sorted[(sorted.length * q).floor().clamp(0, sorted.length - 1)];
    debugPrint('flutterbench: ${_build.length} frames/s | per frame: build ${avg(_build).toStringAsFixed(2)} ms, '
        'raster ${avg(_raster).toStringAsFixed(2)} ms, total ${avg(_total).toStringAsFixed(2)} ms '
        '(p95 ${p(0.95).toStringAsFixed(2)}, max ${sorted.last.toStringAsFixed(2)}) | '
        'frame gap avg ${avg(gaps).toStringAsFixed(1)} max ${gaps.reduce((a, b) => a > b ? a : b).toStringAsFixed(1)}');
    _build.clear();
    _raster.clear();
    _total.clear();
    _gaps.clear();
    _clock.reset();
  }
}
