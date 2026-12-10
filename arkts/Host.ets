import { common } from '@kit.AbilityKit';
import { AllblueOhosHost as SharedOhosHost } from '../platforms/ohos/src/main/ets/AllblueOhosHost';

export class AllblueOhosHost {
  private static installed?: AllblueOhosHost;
  private readonly host: SharedOhosHost;

  private constructor(host: SharedOhosHost) { this.host = host; }

  static initialize(context: common.Context): AllblueOhosHost {
    if (AllblueOhosHost.installed === undefined) {
      AllblueOhosHost.installed = new AllblueOhosHost(SharedOhosHost.install(context));
    }
    return AllblueOhosHost.installed;
  }

  static install(context: common.Context): AllblueOhosHost { return AllblueOhosHost.initialize(context); }
  setUiAbilityContext(context?: common.UIAbilityContext): void { this.host.setUiAbilityContext(context); }
  clearUiAbilityContext(context: common.UIAbilityContext): void { this.host.clearUiAbilityContext(context); }
}
