type Work<T> = { result: Promise<T>; start: () => void };

// A manual request promotes an already queued refresh without issuing another fetch.
// Map insertion order provides FIFO within each priority level.
export class RefreshQueue<T> {
  private readonly limit: number;
  private readonly running = new Map<string, Promise<T>>();
  private readonly manual = new Map<string, Work<T>>();
  private readonly idle = new Map<string, Work<T>>();

  constructor(limit = 3) {
    if (!Number.isSafeInteger(limit) || limit < 1) throw new RangeError('Invalid concurrency');
    this.limit = limit;
  }

  request(key: string, interactive: boolean, task: () => Promise<T>): Promise<T> {
    const active = this.running.get(key);
    if (active) return active;
    const queued = this.manual.get(key) ?? this.idle.get(key);
    if (queued) {
      if (interactive && this.idle.delete(key)) this.manual.set(key, queued);
      return queued.result;
    }

    let start!: () => void;
    const work = new Promise<T>((resolve, reject) => {
      start = () => { void Promise.resolve().then(task).then(resolve, reject); };
    });
    const result = work.finally(() => {
      this.running.delete(key);
      this.drain();
    });
    const queue = interactive ? this.manual : this.idle;
    queue.set(key, { result, start });
    this.drain();
    return result;
  }

  private drain() {
    while (this.running.size < this.limit) {
      const queue = this.manual.size ? this.manual : this.idle;
      const next = queue.entries().next();
      if (next.done) return;
      const [key, job] = next.value;
      queue.delete(key);
      this.running.set(key, job.result);
      job.start();
    }
  }
}
