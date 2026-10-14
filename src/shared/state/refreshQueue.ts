// One request at a time; changes received during it cause one fresh read.
export function createRefreshQueue<T>(
  read: () => Promise<T>,
  apply: (value: T) => void,
  fail: (error: unknown) => void,
  settled: () => void,
) {
  let active = false;
  let revision = 0;
  let readingRevision = 0;
  let pending: Promise<void> | null = null;
  let dirty = false;
  return {
    activate() {
      active = true;
    },
    cancel() {
      active = false;
      revision++;
      dirty = false;
    },
    invalidate() {
      revision++;
    },
    refresh(): Promise<void> {
      if (!active) return Promise.resolve();
      if (pending) {
        if (revision !== readingRevision) dirty = true;
        return pending;
      }
      pending = (async () => {
        do {
          dirty = false;
          const started = revision;
          readingRevision = started;
          try {
            const value = await read();
            if (active && started === revision) apply(value);
          } catch (error) {
            if (active && started === revision) fail(error);
          }
        } while (active && dirty);
        if (active) settled();
      })().finally(() => {
        pending = null;
      });
      return pending;
    },
  };
}
