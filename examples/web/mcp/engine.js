// WebAssembly の組版エンジンを Node.js から使う。
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const FONTS = ['NotoSerifJP-Regular', 'NotoSerifJP-Bold', 'NotoSansJP-Regular', 'NotoSansJP-Bold'];

export class Engine {
  #folder;
  #module;
  #wasm;
  #fonts;
  #images;

  /** folder には engine.wasm と fonts フォルダーを置く。 */
  constructor(folder) {
    this.#folder = folder;
  }

  #start() {
    if (this.#wasm) return;
    this.#module ??= new WebAssembly.Module(readFileSync(join(this.#folder, 'engine.wasm')));
    this.#wasm = new WebAssembly.Instance(this.#module, {}).exports;
    this.#fonts = new Set();
    this.#images = new Set();
  }

  #put(bytes) {
    const pointer = this.#wasm.pine_alloc(bytes.length);
    new Uint8Array(this.#wasm.memory.buffer).set(bytes, pointer);
    return [pointer, bytes.length];
  }

  #call(name, ...values) {
    try {
      const ok = this.#wasm[name](...values);
      const { memory, pine_output, pine_output_length } = this.#wasm;
      const bytes = Buffer.from(new Uint8Array(memory.buffer, pine_output(), pine_output_length()));
      if (!ok) throw new Error(bytes.toString());
      return bytes;
    } catch (error) {
      if (!(error instanceof WebAssembly.RuntimeError)) throw error;
      // 途中で止まった WebAssembly の状態は信用できないので、次は最初から始める。
      this.#wasm = undefined;
      throw new Error('組版の途中で問題が起きました。文章か設定を変えてください。');
    }
  }

  /** 画像として読めることを確かめる。 */
  checkImage(bytes) {
    this.#start();
    const key = Buffer.from('check');
    this.#call('pine_add_image', ...this.#put(key), ...this.#put(bytes));
    this.#wasm.pine_remove_image(...this.#put(key));
  }

  /** 紙面を組み、ページ数と直すべき点を返す。images は、原稿に書いた名前から画像の内容を引く Map。 */
  compose(options, images = new Map()) {
    this.#start();
    const needed = [options.sans ? 2 : 0];
    if (/^#{1,3}[ 　]/m.test(options.text)) needed.push(options.sans || options.sansHeadings ? 3 : 1);
    if (/^\s*\||\*\*/m.test(options.text)) needed.push(options.sans ? 3 : 1);
    for (const slot of needed) {
      if (this.#fonts.has(slot)) continue;
      this.#call('pine_add_font', slot, ...this.#put(readFileSync(join(this.#folder, 'fonts', `${FONTS[slot]}.otf`))));
      this.#fonts.add(slot);
    }
    // 内容から決まる識別子を使い、同じ画像を読み直さない。
    const keys = new Map([...images].map(([name, bytes]) => [name, createHash('sha256').update(bytes).digest('hex')]));
    for (const key of this.#images) {
      if ([...keys.values()].includes(key)) continue;
      this.#wasm.pine_remove_image(...this.#put(Buffer.from(key)));
      this.#images.delete(key);
    }
    for (const [name, key] of keys) {
      if (this.#images.has(key)) continue;
      this.#call('pine_add_image', ...this.#put(Buffer.from(key)), ...this.#put(images.get(name)));
      this.#images.add(key);
    }
    this.#call('pine_compose', ...this.#put(Buffer.from(JSON.stringify({ ...options, images: Object.fromEntries(keys) }))));
    return JSON.parse(this.#call('pine_check').toString());
  }

  /** 最後に組んだ紙面の、1 から数えたページを PNG にする。 */
  png(page, width) {
    return this.#call('pine_png', page, width);
  }

  /** 最後に組んだ紙面を PDF にする。 */
  pdf() {
    return this.#call('pine_pdf');
  }
}
