// Both pages receive the same scroll trajectory and the same sequence of update ticks.
async ({scenario, duration, refresh, origin, drive = true}) => {
  const ticksPerSecond = 30;
  const scrollSpeed = 900;
  const scrollRange = 1800;
  const timestamps = [];
  const firstTick = drive && scenario === "live-tiles" ? window.__comparisonStep(0, 0) : 0;
  let applied = 0;
  let error = 0;
  let maxOffset = 0;
  let start;
  await new Promise(resolve => {
    const frame = timestamp => {
      start ??= timestamp;
      timestamps.push(timestamp);
      const elapsed = Math.min(timestamp - start, duration);
      if (drive) {
        if (scenario === "live-tiles") {
          applied = window.__comparisonStep(0, firstTick + Math.floor(elapsed * ticksPerSecond / 1000)) - firstTick;
        } else {
          const phase = (elapsed * scrollSpeed / 1000) % (2 * scrollRange);
          const target = Math.round(Math.min(phase, 2 * scrollRange - phase));
          const actual = window.__comparisonStep(origin + target, 0) - origin;
          error = Math.max(error, Math.abs(target - actual));
          maxOffset = Math.max(maxOffset, actual);
          applied++;
        }
      }
      if (timestamp - start >= duration) {
        resolve();
      } else if (drive) {
        // Let DeltaUI's queued wake register its paint callback before the next driver
        // callback. Otherwise the driver updates the scene ahead of the pending paint
        // and two offsets collapse into one on alternating display intervals.
        setTimeout(() => requestAnimationFrame(frame), 0);
      } else {
        requestAnimationFrame(frame);
      }
    };
    requestAnimationFrame(frame);
  });
  const gaps = timestamps.slice(1).map((ts, i) => ts - timestamps[i]);
  const span = (timestamps.at(-1) - timestamps[0]) / 1000;
  return {gaps, span, applied, error, maxOffset, late: gaps.filter(gap => gap > 1500 / refresh).length};
}
