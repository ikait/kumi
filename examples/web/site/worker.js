'use strict';
// 組版は時間がかかることがあるので、入力を妨げないよう画面とは別のスレッドで行う。
let engine;

function put(bytes) {
  const pointer = engine.pine_alloc(bytes.length);
  new Uint8Array(engine.memory.buffer).set(bytes, pointer);
  return [pointer, bytes.length];
}

function output(ok) {
  const bytes = new Uint8Array(engine.memory.buffer, engine.pine_output(), engine.pine_output_length()).slice();
  if (!ok) throw new Error(new TextDecoder().decode(bytes));
  return bytes;
}

const actions = {
  async start({ bytes }) {
    engine = (await WebAssembly.instantiate(bytes, {})).instance.exports;
  },
  font({ slot, bytes, index = 0, weight = 0 }) {
    output(engine.pine_add_font(slot, index, weight, ...put(new Uint8Array(bytes))));
  },
  readFont({ bytes }) {
    return JSON.parse(new TextDecoder().decode(output(engine.pine_read_font(...put(new Uint8Array(bytes))))));
  },
  image({ key, bytes }) {
    output(engine.pine_add_image(...put(new TextEncoder().encode(key)), ...put(new Uint8Array(bytes))));
  },
  forget({ key }) {
    engine.pine_remove_image(...put(new TextEncoder().encode(key)));
  },
  compose({ options }) {
    const bytes = output(engine.pine_compose(...put(new TextEncoder().encode(JSON.stringify(options)))));
    return JSON.parse(new TextDecoder().decode(bytes));
  },
  pdf() {
    return output(engine.pine_pdf());
  },
};

let queue = Promise.resolve();
onmessage = ({ data }) => {
  queue = queue.then(async () => {
    try {
      postMessage({ id: data.id, result: await actions[data.action](data) });
    } catch (error) {
      postMessage({ id: data.id, error: error.message, fatal: error instanceof WebAssembly.RuntimeError });
    }
  });
};
