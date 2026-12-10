import native from 'liballblue_ohos_napi.so';
import { bindNative } from './src/main/ets/Native';
import { NapiApi } from './src/main/ets/Napi';

bindNative(new NapiApi(native));

export * from './src/main/ets/Public';
export { AllblueOhosHost } from './Host';
