// A second copy of BridgeCraft, which opens files so that a strange one can't stop
// the page. It draws nothing. If it stops itself, the page starts another one.
import init, { check, picture } from './bridgecraft.js';

let ready;
onmessage = async ({ data }) => {
  if (data.module) {
    ready = init({ module_or_path: data.module });
    ready.then(() => postMessage({ ready: true }), () => postMessage({ broken: true }));
    return;
  }
  try {
    await ready;
    if (data.what === 'check') { postMessage({ why: check(data.name, data.bytes) }); return; }
    const made = picture(data.name, data.bytes, data.side);
    if (!made) { postMessage({}); return; }
    const { width, height } = made;
    const pixels = made.pixels();
    postMessage({ width, height, pixels }, [pixels.buffer]);
  } catch {
    postMessage({ broken: true });
  }
};
