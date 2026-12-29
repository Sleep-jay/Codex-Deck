import { test } from 'node:test';
import assert from 'node:assert/strict';
import { RefreshQueue } from '../src/sync/RefreshQueue.ts';

test('manual requests promote queued work, preserving identity and FIFO', async () => {
  const queue = new RefreshQueue(1);
  const gate = Promise.withResolvers();
  const calls = [];
  const request = (key, manual = false) => queue.request(key, manual, async () => {
    calls.push(key);
    if (key === 'a') await gate.promise;
    return key;
  });
  const a = request('a');
  assert.equal(a, request('a', true));
  const b = request('b'), c = request('c'), d = request('d', true);
  assert.equal(c, request('c', true));
  gate.resolve();
  await Promise.all([a,b,c,d]);
  assert.deepEqual(calls, ['a','d','c','b']);
});

test('a failed job releases its slot and can be retried', async () => {
  const queue = new RefreshQueue(1);
  const first = queue.request('a', true, () => {throw Error('offline')});
  const second = queue.request('b', false, async () => 42);
  await assert.rejects(first,/offline/);
  assert.equal(await second,42);
  assert.equal(await queue.request('a', true, async () => 7),7);
});

test('concurrency stays bounded even for unrelated accounts', async () => {
  const queue = new RefreshQueue(3);
  let active = 0, peak = 0;
  await Promise.all(Array.from({length:16}, (_,i) => queue.request(String(i), false, async () => {
    peak = Math.max(peak, ++active);
    await new Promise(resolve => setImmediate(resolve));
    active--;
  })));
  assert.equal(peak, 3);
});
