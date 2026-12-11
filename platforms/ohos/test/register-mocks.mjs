import { registerHooks, stripTypeScriptTypes } from 'node:module';
import { readFileSync } from 'node:fs';

globalThis.canIUse = () => true;
export const serialKitLoads = { count: 0 };
const mocks = new URL('./kits.mjs', import.meta.url).href;
registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith('@kit.') || specifier === 'liballblue_ohos_napi.so') {
      return { shortCircuit: true, url: mocks };
    }
    if (context.parentURL?.endsWith('.ets') && specifier.startsWith('./')) {
      return next(specifier + '.ets', context);
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (url.endsWith('.ets')) {
      if (url.endsWith('/SerialKit.ets')) serialKitLoads.count++;
      return { shortCircuit: true, format: 'module', source: stripTypeScriptTypes(
        readFileSync(new URL(url), 'utf8'), { mode: 'transform', sourceUrl: url }
      ) };
    }
    return next(url, context);
  },
});
