// The benchmark page (crates/gallery/src/pages/bench.rs) in Flutter: a dense dashboard fed by
// live data. Written the way a Flutter developer would: state in one StatefulWidget, live values
// through listenables, RepaintBoundary around what changes every tick, lazy lists for the long
// ones. Differences to the Rust page are listed in README.md.
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'data.dart';

/// The page is narrower than this on a phone: rows lose their tags, team and status.
const narrow = 700.0;

/// Mirrors `cap()` of the Rust page: at most [px], and never wider than the room there is.
Widget capped(double px, Widget child) =>
    ConstrainedBox(constraints: BoxConstraints(maxWidth: px), child: child);

const bool eagerLog = bool.fromEnvironment('EAGER_LOG');

class BenchPage extends StatefulWidget {
  const BenchPage({super.key, required this.scroll, required this.liveOnStart});
  final ScrollController scroll;
  final bool liveOnStart;

  @override
  State<BenchPage> createState() => _BenchPageState();
}

enum SortBy { none, name, score }

class _BenchPageState extends State<BenchPage> {
  final live = Live();
  final rng = Rng(17);
  Timer? timer;

  late bool liveOn = widget.liveOnStart;
  int rate = 16;
  int count = 10000;
  int cells = 800;
  String query = '';
  SortBy sort = SortBy.none;
  Timer? debounce;
  final starred = <int>{};

  late List<Person> people;
  late List<int> shown;
  late final List<Order> orders = makeOrders(orderCount);
  final selectedOrders = <int>{};

  @override
  void initState() {
    super.initState();
    _newPeople();
    live.resetHeat(cells);
    _restartTimer();
  }

  @override
  void dispose() {
    timer?.cancel();
    debounce?.cancel();
    super.dispose();
  }

  void _newPeople() {
    people = makePeople(count);
    live.resetLoads(people.length);
    _refilter();
  }

  /// Filtering and sorting go over every row, on every keystroke (after the debounce).
  void _refilter() {
    final q = query.toLowerCase();
    final ids = <int>[
      for (var i = 0; i < people.length; i++)
        if (q.isEmpty ||
            people[i].name.toLowerCase().contains(q) ||
            people[i].team.toLowerCase().contains(q) ||
            people[i].tags.any((t) => t.contains(q)))
          i,
    ];
    switch (sort) {
      case SortBy.none:
        break;
      case SortBy.name:
        ids.sort((a, b) => people[a].name.compareTo(people[b].name));
      case SortBy.score:
        ids.sort((a, b) => people[b].score.compareTo(people[a].score));
    }
    shown = ids;
  }

  void _restartTimer() {
    timer?.cancel();
    timer = Timer.periodic(Duration(milliseconds: rate), (_) {
      if (liveOn) live.step(rng, people);
    });
  }

  @override
  Widget build(BuildContext context) {
    final phone = MediaQuery.sizeOf(context).width < narrow;
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return SingleChildScrollView(
      controller: widget.scroll,
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('Benchmark', style: theme.textTheme.headlineMedium),
          const SizedBox(height: 4),
          capped(
            900,
            Text(
              'A dense dashboard for finding performance problems: thousands of widgets, big '
              'lists, a table, a tree, charts and a log, all fed by live data.',
              style: TextStyle(color: muted),
            ),
          ),
          const SizedBox(height: 16),
          _controls(muted),
          const SizedBox(height: 16),
          Wrap(
            spacing: 12,
            runSpacing: 12,
            children: [for (var i = 0; i < kpiCount; i++) KpiTile(live: live, index: i)],
          ),
          const SizedBox(height: 16),
          _chartCard(),
          const SizedBox(height: 16),
          _peopleCard(phone, muted),
          const SizedBox(height: 16),
          Wrap(
            spacing: 16,
            runSpacing: 16,
            children: [
              OrdersTable(orders: orders, selected: selectedOrders, phone: phone),
              const TreeCard(),
            ],
          ),
          const SizedBox(height: 16),
          _heatCard(),
          const SizedBox(height: 16),
          capped(900, EventLog(live: live)),
        ],
      ),
    );
  }

  Widget _card(Widget child, {double padding = 8}) => Card(
        margin: EdgeInsets.zero,
        child: Padding(padding: EdgeInsets.all(padding), child: child),
      );

  Widget _segmented<T>(T value, List<(T, String)> options, void Function(T) onChange) =>
      SegmentedButton<T>(
        showSelectedIcon: false,
        style: const ButtonStyle(visualDensity: VisualDensity.compact),
        segments: [for (final (v, label) in options) ButtonSegment(value: v, label: Text(label))],
        selected: {value},
        onSelectionChanged: (s) => setState(() => onChange(s.first)),
      );

  Widget _controls(Color muted) => _card(
        Wrap(
          spacing: 12,
          runSpacing: 12,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Row(mainAxisSize: MainAxisSize.min, children: [
              Switch(value: liveOn, onChanged: (v) => setState(() => liveOn = v)),
              const SizedBox(width: 8),
              const Text('Live updates'),
            ]),
            _segmented(rate, const [(16, '16 ms'), (100, '100 ms'), (500, '500 ms')], (v) {
              rate = v;
              _restartTimer();
            }),
            _segmented(count, const [(1000, '1k rows'), (10000, '10k'), (100000, '100k')], (v) {
              count = v;
              _newPeople();
            }),
            _segmented(cells, const [(0, 'No cells'), (800, '800'), (3000, '3000')], (v) {
              cells = v;
              live.resetHeat(v);
            }),
            ListenableBuilder(
              listenable: live.changed,
              builder: (_, _) => Text('tick ${live.tick}', style: TextStyle(color: muted)),
            ),
          ],
        ),
        padding: 12,
      );

  Widget _chartCard() => _card(
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text('$seriesCount series × $pointsPerSeries points',
                style: TextStyle(fontWeight: FontWeight.bold)),
            const SizedBox(height: 6),
            capped(
              900,
              RepaintBoundary(
                child: SizedBox(
                  width: double.infinity,
                  height: 240,
                  child: CustomPaint(
                    painter: ChartPainter(
                      live,
                      Theme.of(context).colorScheme.surfaceContainerHighest,
                      Theme.of(context).colorScheme.outlineVariant,
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      );

  Widget _peopleCard(bool phone, Color muted) => _card(
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Wrap(
              spacing: 12,
              runSpacing: 8,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                const Text('People', style: TextStyle(fontWeight: FontWeight.bold)),
                SizedBox(
                  width: 240,
                  height: 40,
                  child: TextField(
                    decoration: const InputDecoration(
                      isDense: true,
                      hintText: 'Search',
                      prefixIcon: Icon(Icons.search, size: 18),
                      border: OutlineInputBorder(),
                    ),
                    onChanged: (v) {
                      debounce?.cancel();
                      debounce = Timer(const Duration(milliseconds: 200), () {
                        setState(() {
                          query = v;
                          _refilter();
                        });
                      });
                    },
                  ),
                ),
                _segmented(sort, const [
                  (SortBy.none, 'Unsorted'),
                  (SortBy.name, 'Name'),
                  (SortBy.score, 'Score'),
                ], (v) {
                  sort = v;
                  _refilter();
                }),
                Text(
                  '${shown.length} of ${people.length} shown, ${starred.length} starred',
                  style: TextStyle(color: muted),
                ),
              ],
            ),
            const SizedBox(height: 8),
            capped(
              900,
              SizedBox(
                height: 420,
                child: ListView.builder(
                  itemExtent: 48,
                  itemCount: shown.length,
                  itemBuilder: (context, i) {
                    final id = shown[i];
                    return PersonRow(
                      key: ValueKey(id),
                      index: i,
                      id: id,
                      person: people[id],
                      live: live,
                      phone: phone,
                      starred: starred.contains(id),
                      onStar: () => setState(() {
                        if (!starred.remove(id)) starred.add(id);
                      }),
                    );
                  },
                ),
              ),
            ),
          ],
        ),
      );

  Widget _heatCard() => _card(
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Heat map: $cells reactive cells',
                style: const TextStyle(fontWeight: FontWeight.bold)),
            const SizedBox(height: 6),
            capped(900, HeatMap(key: ValueKey(live.heat), live: live)),
          ],
        ),
      );
}

// --- KPI tile -----------------------------------------------------------------------------------

const kpiNames = [
  'Requests', 'Latency', 'Errors', 'CPU', 'Memory', 'Disk', //
  'Users', 'Sessions', 'Queue', 'Cache hits', 'Builds', 'Deploys',
];

class KpiTile extends StatelessWidget {
  const KpiTile({super.key, required this.live, required this.index});
  final Live live;
  final int index;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return RepaintBoundary(
      child: Card(
        margin: EdgeInsets.zero,
        child: Padding(
          padding: const EdgeInsets.all(10),
          child: SizedBox(
            width: 150,
            child: ListenableBuilder(
              listenable: live.changed,
              builder: (context, _) {
                final k = live.kpis[index];
                final value = k.last;
                final delta = k.last - k[k.length - 2];
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(children: [
                      Expanded(
                        child: Text(kpiNames[index],
                            maxLines: 1,
                            overflow: TextOverflow.clip,
                            style: TextStyle(color: colors.onSurfaceVariant)),
                      ),
                      Badge2('${delta >= 0 ? '+' : ''}${(delta * 100).toStringAsFixed(1)}%'),
                    ]),
                    const SizedBox(height: 4),
                    Text((value * 10000).toStringAsFixed(0),
                        style: const TextStyle(fontSize: 22, fontWeight: FontWeight.bold)),
                    const SizedBox(height: 4),
                    CustomPaint(
                      size: const Size(130, 32),
                      painter: SparkPainter(k, palette[index % 8]),
                    ),
                    const SizedBox(height: 4),
                    ProgressWithText(value: value),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

class Badge2 extends StatelessWidget {
  const Badge2(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) => DecoratedBox(
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.secondaryContainer,
          borderRadius: BorderRadius.circular(10),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
          child: Text(text, style: const TextStyle(fontSize: 11)),
        ),
      );
}

class ProgressWithText extends StatelessWidget {
  const ProgressWithText({super.key, required this.value});
  final double value;

  @override
  Widget build(BuildContext context) => SizedBox(
        height: 16,
        child: Stack(
          alignment: Alignment.center,
          children: [
            Positioned.fill(
              child: ClipRRect(
                borderRadius: BorderRadius.circular(3),
                child: LinearProgressIndicator(value: value),
              ),
            ),
            Text('${(value * 100).round()}%', style: const TextStyle(fontSize: 11)),
          ],
        ),
      );
}

Path polyline(List<double> values, Rect rect) {
  final path = Path();
  final dx = rect.width / (math.max(values.length, 2) - 1);
  for (var i = 0; i < values.length; i++) {
    final x = rect.left + i * dx, y = rect.bottom - values[i] * rect.height;
    i == 0 ? path.moveTo(x, y) : path.lineTo(x, y);
  }
  return path;
}

class SparkPainter extends CustomPainter {
  SparkPainter(this.values, this.color);
  final List<double> values;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = (Offset.zero & size).deflate(2);
    canvas.drawPath(
      polyline(values, rect),
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5
        ..strokeJoin = StrokeJoin.round
        ..strokeCap = StrokeCap.round
        ..color = color,
    );
  }

  @override
  bool shouldRepaint(SparkPainter old) => true;
}

class ChartPainter extends CustomPainter {
  ChartPainter(this.live, this.background, this.grid) : super(repaint: live.changed);
  final Live live;
  final Color background;
  final Color grid;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(Offset.zero & size, Paint()..color = background);
    final thin = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1
      ..color = grid;
    for (var i = 1; i < 10; i++) {
      final y = size.height * i / 10;
      canvas.drawLine(Offset(0, y), Offset(size.width, y), thin);
    }
    final rect = (Offset.zero & size).deflate(8);
    for (var i = 0; i < live.series.length; i++) {
      canvas.drawPath(
        polyline(live.series[i], rect),
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.5
          ..strokeJoin = StrokeJoin.round
          ..strokeCap = StrokeCap.round
          ..color = palette[i % 8],
      );
    }
  }

  @override
  bool shouldRepaint(ChartPainter old) => true;
}

// --- People list --------------------------------------------------------------------------------

class PersonRow extends StatelessWidget {
  const PersonRow({
    super.key,
    required this.index,
    required this.id,
    required this.person,
    required this.live,
    required this.phone,
    required this.starred,
    required this.onStar,
  });
  final int index;
  final int id;
  final Person person;
  final Live live;
  final bool phone;
  final bool starred;
  final VoidCallback onStar;

  Color _statusColor(ColorScheme c) => switch (person.status) {
        Status.online => Colors.green,
        Status.busy => c.error,
        Status.away => Colors.orange,
        Status.offline => c.onSurfaceVariant,
      };

  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    final initials = person.name.split(' ').map((s) => s[0]).join();
    return Container(
      color: index.isOdd ? c.surfaceContainerLow : null,
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      child: Row(
        children: [
          CircleAvatar(
            radius: 16,
            backgroundColor: c.primaryContainer,
            child: Text(initials, style: const TextStyle(fontSize: 12)),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Text(person.name,
                    maxLines: 1,
                    overflow: TextOverflow.clip,
                    style: const TextStyle(fontWeight: FontWeight.bold)),
                Text(person.email,
                    maxLines: 1,
                    overflow: TextOverflow.clip,
                    style: TextStyle(color: c.onSurfaceVariant, fontSize: 12)),
              ],
            ),
          ),
          if (!phone) ...[
            const SizedBox(width: 10),
            for (final tag in person.tags)
              Padding(
                padding: const EdgeInsets.only(right: 4),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    border: Border.all(color: c.outlineVariant),
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                    child: Text(tag, style: const TextStyle(fontSize: 11)),
                  ),
                ),
              ),
            const SizedBox(width: 6),
            SizedBox(
              width: 70,
              child: Text(person.team,
                  maxLines: 1,
                  overflow: TextOverflow.clip,
                  style: TextStyle(color: c.onSurfaceVariant)),
            ),
            SizedBox(
              width: 56,
              child: Text(person.status.label, style: TextStyle(color: _statusColor(c))),
            ),
          ],
          const SizedBox(width: 10),
          SizedBox(
            width: phone ? 56 : 90,
            child: ListenableBuilder(
              listenable: live.changed,
              builder: (_, _) => ProgressWithText(value: live.loads[id]),
            ),
          ),
          const SizedBox(width: 10),
          SizedBox(width: 44, child: Text('${person.score}')),
          IconButton(
            onPressed: onStar,
            visualDensity: VisualDensity.compact,
            iconSize: 16,
            style: starred ? IconButton.styleFrom(backgroundColor: c.primary) : null,
            color: starred ? c.onPrimary : null,
            icon: const Icon(Icons.star),
          ),
        ],
      ),
    );
  }
}

// --- Orders table -------------------------------------------------------------------------------

class OrdersTable extends StatefulWidget {
  const OrdersTable({super.key, required this.orders, required this.selected, required this.phone});
  final List<Order> orders;
  final Set<int> selected;
  final bool phone;

  @override
  State<OrdersTable> createState() => _OrdersTableState();
}

class _OrdersTableState extends State<OrdersTable> {
  late List<int> order = List.generate(widget.orders.length, (i) => i);
  int? sortColumn;
  bool ascending = true;

  late final columns = <(String, double?, Comparable Function(Order))>[
    ('Order', widget.phone ? 64 : 80, (o) => o.id),
    ('Customer', null, (o) => o.customer),
    if (!widget.phone) ('Product', 100, (o) => o.product),
    if (!widget.phone) ('Qty', 60, (o) => o.quantity),
    ('Total', widget.phone ? 76 : 100, (o) => o.cents),
    ('Status', widget.phone ? 72 : 90, (o) => o.status),
  ];

  void _sort(int column) {
    setState(() {
      ascending = sortColumn == column ? !ascending : true;
      sortColumn = column;
      final key = columns[column].$3;
      order.sort((a, b) {
        final r = key(widget.orders[a]).compareTo(key(widget.orders[b]));
        return ascending ? r : -r;
      });
    });
  }

  Widget _cell(int column, Order o, TextStyle? style) {
    final text = switch (columns[column].$1) {
      'Order' => '#${o.id}',
      'Customer' => o.customer,
      'Product' => o.product,
      'Qty' => '${o.quantity}',
      'Total' => o.total,
      _ => o.status,
    };
    if (columns[column].$1 == 'Status') return Badge2(text);
    return Text(text, maxLines: 1, overflow: TextOverflow.clip, style: style);
  }

  Widget _row(List<Widget> cells) {
    return Row(children: [
      for (var c = 0; c < columns.length; c++)
        columns[c].$2 == null
            ? Expanded(child: Padding(padding: const EdgeInsets.symmetric(horizontal: 6), child: cells[c]))
            : SizedBox(
                width: columns[c].$2,
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 6),
                  child: Align(alignment: Alignment.centerLeft, child: cells[c]),
                ),
              ),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            const Text('$orderCount orders', style: TextStyle(fontWeight: FontWeight.bold)),
            const SizedBox(height: 6),
            SizedBox(
              height: 380,
              width: math.min(680, MediaQuery.sizeOf(context).width - 84),
              child: Column(
                children: [
                  SizedBox(
                    height: 32,
                    child: _row([
                      for (var i = 0; i < columns.length; i++)
                        InkWell(
                          onTap: () => _sort(i),
                          child: Text(
                            columns[i].$1 + (sortColumn == i ? (ascending ? ' ▲' : ' ▼') : ''),
                            style: const TextStyle(fontWeight: FontWeight.bold),
                          ),
                        ),
                    ]),
                  ),
                  const Divider(height: 1),
                  Expanded(
                    child: ListView.builder(
                      itemExtent: 28,
                      itemCount: order.length,
                      itemBuilder: (context, i) {
                        final id = order[i];
                        final o = widget.orders[id];
                        final picked = widget.selected.contains(id);
                        return InkWell(
                          onTap: () => setState(() {
                            if (!widget.selected.remove(id)) widget.selected.add(id);
                          }),
                          child: Container(
                            color: picked ? c.primaryContainer : null,
                            child: _row([for (var k = 0; k < columns.length; k++) _cell(k, o, null)]),
                          ),
                        );
                      },
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 6),
            Text('${widget.selected.length} selected',
                style: TextStyle(color: c.onSurfaceVariant)),
          ],
        ),
      ),
    );
  }
}

// --- Tree ---------------------------------------------------------------------------------------

class TreeCard extends StatefulWidget {
  const TreeCard({super.key});

  @override
  State<TreeCard> createState() => _TreeCardState();
}

class _TreeCardState extends State<TreeCard> {
  final expanded = <String>{};

  List<String> _visible() {
    final out = <String>[];
    void walk(String path) {
      out.add(path);
      if (expanded.contains(path)) treeChildren(path).forEach(walk);
    }

    for (var i = 0; i < 20; i++) {
      walk('root $i');
    }
    return out;
  }

  @override
  Widget build(BuildContext context) {
    final nodes = _visible();
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            const Text('Tree, 8 children per level', style: TextStyle(fontWeight: FontWeight.bold)),
            const SizedBox(height: 6),
            SizedBox(
              height: 380,
              width: math.min(260, MediaQuery.sizeOf(context).width - 84),
              child: ListView.builder(
                itemExtent: 28,
                itemCount: nodes.length,
                itemBuilder: (context, i) {
                  final path = nodes[i];
                  final open = expanded.contains(path);
                  return InkWell(
                    onTap: hasChildren(path)
                        ? () => setState(() => open ? expanded.remove(path) : expanded.add(path))
                        : null,
                    child: Padding(
                      padding: EdgeInsets.only(left: depthOf(path) * 16.0),
                      child: Row(children: [
                        SizedBox(
                          width: 20,
                          child: hasChildren(path)
                              ? Icon(open ? Icons.expand_more : Icons.chevron_right, size: 18)
                              : null,
                        ),
                        Text(path.split('/').last),
                      ]),
                    ),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
  }
}

// --- Heat map -----------------------------------------------------------------------------------

class HeatMap extends StatelessWidget {
  const HeatMap({super.key, required this.live});
  final Live live;

  @override
  Widget build(BuildContext context) {
    final n = live.heat.length;
    if (n == 0) return const SizedBox.shrink();
    final columns = math.max(1, math.sqrt(n).ceil()) * 2;
    final accent = Theme.of(context).colorScheme.primary;
    return RepaintBoundary(
      child: GridView.builder(
        shrinkWrap: true,
        physics: const NeverScrollableScrollPhysics(),
        padding: EdgeInsets.zero,
        itemCount: n,
        gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: columns,
          mainAxisSpacing: 2,
          crossAxisSpacing: 2,
          mainAxisExtent: 12,
        ),
        itemBuilder: (context, i) => ValueListenableBuilder<double>(
          valueListenable: live.heat[i],
          builder: (_, v, _) => DecoratedBox(
            decoration: BoxDecoration(
              color: accent.withValues(alpha: 0.1 + 0.9 * v),
              borderRadius: BorderRadius.circular(2),
            ),
          ),
        ),
      ),
    );
  }
}

// --- Event log ----------------------------------------------------------------------------------

class EventLog extends StatelessWidget {
  const EventLog({super.key, required this.live});
  final Live live;

  Color _color(LineKind kind, ColorScheme c) => switch (kind) {
        LineKind.output => c.onSurface,
        LineKind.error => c.error,
        LineKind.success => Colors.green,
        LineKind.warning => Colors.orange,
      };

  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    const mono = TextStyle(fontFamily: 'monospace', fontSize: 12);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Text('Event log (last $logLines lines)',
            style: TextStyle(fontWeight: FontWeight.bold)),
        const SizedBox(height: 6),
        DecoratedBox(
          decoration: BoxDecoration(
            color: c.surfaceContainerHighest,
            border: Border.all(color: c.outlineVariant),
          ),
          child: Column(
            children: [
              Container(
                color: c.surfaceContainerHigh,
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
                child: Row(children: [
                  for (final color in [c.error, Colors.orange, Colors.green])
                    Container(
                      width: 10,
                      height: 10,
                      margin: const EdgeInsets.only(right: 6),
                      decoration: BoxDecoration(color: color, shape: BoxShape.circle),
                    ),
                  const Spacer(),
                  const Text('events', style: TextStyle(fontSize: 11)),
                ]),
              ),
              const Divider(height: 1),
              RepaintBoundary(
                child: SizedBox(
                  height: 220,
                  child: ListenableBuilder(
                    listenable: live.changed,
                    builder: (context, _) {
                      final lines = live.log;
                      if (eagerLog) {
                        // Every line a widget, like the Rust terminal (keyed by what it says).
                        return SingleChildScrollView(
                          reverse: true,
                          padding: const EdgeInsets.all(12),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              for (final l in lines)
                                Text(l.text,
                                    key: ValueKey(l.text),
                                    style: mono.copyWith(color: _color(l.kind, c))),
                            ],
                          ),
                        );
                      }
                      // The newest line at index 0 of a reversed list keeps the view at the end.
                      return ListView.builder(
                        reverse: true,
                        padding: const EdgeInsets.all(12),
                        itemCount: lines.length,
                        itemBuilder: (context, i) {
                          final l = lines[lines.length - 1 - i];
                          return Text(l.text, style: mono.copyWith(color: _color(l.kind, c)));
                        },
                      );
                    },
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
