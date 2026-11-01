// The data of the benchmark page, a port of crates/gallery/src/pages/bench.rs: the same amounts
// of data and the same changes per tick. The random generator is a 32-bit xorshift (Dart on the
// web has no 64-bit integers), so the values differ from the Rust page but not their shape.
import 'dart:ui';

import 'package:flutter/foundation.dart';

class Rng {
  int _s;
  Rng(this._s);

  int next() {
    var x = _s;
    x ^= (x << 13) & 0xFFFFFFFF;
    x ^= x >> 17;
    x ^= (x << 5) & 0xFFFFFFFF;
    _s = x & 0xFFFFFFFF;
    return _s;
  }

  int below(int n) => next() % n;

  /// In 0.0..1.0.
  double unit() => next() / 4294967296.0;

  T pick<T>(List<T> items) => items[below(items.length)];
}

const first = [
  'Ada', 'Grace', 'Linus', 'Margaret', 'Ken', 'Barbara', 'Dennis', 'Frances', //
  'Alan', 'Radia', 'Edsger', 'Hedy', 'John', 'Katherine', 'Niklaus', 'Sophie',
];
const last = [
  'Lovelace', 'Hopper', 'Torvalds', 'Hamilton', 'Thompson', 'Liskov', 'Ritchie', //
  'Allen', 'Turing', 'Perlman', 'Dijkstra', 'Lamarr', 'Backus', 'Johnson', 'Wirth', 'Wilson',
];
const teams = ['Platform', 'Design', 'Mobile', 'Data', 'Security', 'Growth', 'Support', 'Infra'];
const tags = ['rust', 'oncall', 'remote', 'lead', 'intern', 'mentor', 'gpu', 'web', 'android', 'a11y'];
const products = ['Keyboard', 'Monitor', 'Laptop', 'Headset', 'Dock', 'Webcam', 'Chair', 'Desk lamp'];
const orderStatus = ['paid', 'shipped', 'refunded', 'open', 'cancelled'];

enum Status {
  online('online'),
  away('away'),
  busy('busy'),
  offline('offline');

  const Status(this.label);
  final String label;
}

class Person {
  Person(this.name, this.email, this.team, this.tags, this.status, this.score);
  final String name;
  final String email;
  final String team;
  final List<String> tags;
  final Status status;
  final int score;
}

List<Person> makePeople(int count) {
  final rng = Rng(0x9e3779b9);
  return List.generate(count, (i) {
    final f = rng.pick(first), l = rng.pick(last);
    final t = List.generate(rng.below(4), (_) => rng.pick(tags));
    return Person(
      '$f $l',
      '${f.toLowerCase()}.${l.toLowerCase()}$i@example.com',
      rng.pick(teams),
      t,
      rng.pick(Status.values),
      rng.below(10000),
    );
  });
}

class Order {
  Order(this.id, this.customer, this.product, this.quantity, this.cents, this.status);
  final int id;
  final String customer;
  final String product;
  final int quantity;
  final int cents;
  final String status;

  late final String total = money(cents);
}

String money(int cents) => '${cents ~/ 100}.${(cents % 100).toString().padLeft(2, '0')} €';

List<Order> makeOrders(int count) {
  final rng = Rng(0x25454f6c);
  return List.generate(count, (i) {
    final quantity = 1 + rng.below(20);
    return Order(
      100000 + i,
      '${rng.pick(first)} ${rng.pick(last)}',
      rng.pick(products),
      quantity,
      quantity * (500 + rng.below(50000)),
      rng.pick(orderStatus),
    );
  });
}

/// Children of a tree path: eight per level, five levels deep.
int depthOf(String path) => '/'.allMatches(path).length;
bool hasChildren(String path) => depthOf(path) < 5;
List<String> treeChildren(String path) =>
    hasChildren(path) ? List.generate(8, (i) => '$path/node $i') : const [];

const seriesCount = 8;
const pointsPerSeries = 600;
const kpiCount = 12;
const kpiPoints = 60;
const logLines = 1000;
const orderCount = 20000;

const palette = [
  Color(0xFF4E79A7), Color(0xFFF28E2B), Color(0xFFE15759), Color(0xFF76B7B2), //
  Color(0xFF59A14F), Color(0xFFEDC948), Color(0xFFB07AA1), Color(0xFFFF9DA7),
];

/// A random walk of [len] points in 0.0..1.0.
List<double> walk(Rng rng, int len) {
  var v = rng.unit();
  return List.generate(len, (_) {
    v = (v + (rng.unit() - 0.5) * 0.08).clamp(0.0, 1.0);
    return v;
  });
}

void stepSeries(Rng rng, List<double> series) {
  final lastValue = series.isEmpty ? 0.5 : series.last;
  series.removeAt(0);
  series.add((lastValue + (rng.unit() - 0.5) * 0.08).clamp(0.0, 1.0));
}

enum LineKind { output, error, success, warning }

class LogLine {
  LogLine(this.kind, this.text);
  final LineKind kind;
  final String text;
}

LogLine logLine(Rng rng, String tick, List<Person> people) {
  final who = people[rng.below(people.length)];
  switch (rng.below(6)) {
    case 0:
      return LogLine(LineKind.warning, '[$tick] ${who.name} is slow to respond');
    case 1:
      return LogLine(LineKind.error, '[$tick] request by ${who.email} failed');
    case 2:
      return LogLine(LineKind.success, '[$tick] ${who.name} deployed ${who.team}');
    default:
      return LogLine(LineKind.output, '[$tick] ${who.name} scored ${who.score} in ${who.team}');
  }
}

/// The live data: rewritten on every tick. Everything that shows it listens to [changed] (one
/// notification per tick), the heat map's cells have a notifier each.
class Live {
  Live() {
    final rng = Rng(7);
    series = List.generate(seriesCount, (_) => walk(rng, pointsPerSeries));
    kpis = List.generate(kpiCount, (_) => walk(rng, kpiPoints));
  }

  final changed = ChangeNotifier2();
  int tick = 0;
  late final List<List<double>> series;
  late final List<List<double>> kpis;
  List<double> loads = [];
  List<ValueNotifier<double>> heat = [];
  final List<LogLine> log = [];

  void resetLoads(int count) {
    final rng = Rng(11);
    loads = List.generate(count, (_) => rng.unit());
  }

  void resetHeat(int cells) {
    final rng = Rng(13);
    heat = List.generate(cells, (_) => ValueNotifier(rng.unit()));
  }

  void step(Rng rng, List<Person> people) {
    tick++;
    for (final s in series) {
      stepSeries(rng, s);
    }
    for (final s in kpis) {
      stepSeries(rng, s);
    }
    // A fiftieth of the rows and a tenth of the cells change per tick.
    for (var n = 0; n < loads.length ~/ 50 + 1; n++) {
      if (loads.isEmpty) break;
      loads[rng.below(loads.length)] = rng.unit();
    }
    for (var n = 0; n < heat.length ~/ 10 + 1; n++) {
      if (heat.isEmpty) break;
      heat[rng.below(heat.length)].value = rng.unit();
    }
    if (people.isNotEmpty) {
      // Full from the first tick on, like the Rust page.
      final missing = logLines - log.length;
      if (missing > 0) {
        log.insertAll(0, List.generate(missing, (n) => logLine(rng, '-${missing - n}', people)));
      }
      log.add(logLine(rng, '$tick', people));
      if (log.length > logLines) log.removeRange(0, log.length - logLines);
    }
    changed.notify();
  }
}

/// A [ChangeNotifier] that can be notified from outside.
class ChangeNotifier2 extends ChangeNotifier {
  void notify() => notifyListeners();
}
