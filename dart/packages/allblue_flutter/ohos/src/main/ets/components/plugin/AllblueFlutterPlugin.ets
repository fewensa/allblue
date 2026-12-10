import { common } from '@kit.AbilityKit';
import {
  AbilityAware,
  AbilityPluginBinding,
  FlutterPlugin,
  FlutterPluginBinding
} from '@ohos/flutter_ohos';
import { AllblueOhosHost } from '../../AllblueOhosHost';

/** Provides the application and foreground ability contexts to ALLBlue. */
export default class AllblueFlutterPlugin implements FlutterPlugin, AbilityAware {
  private host?: AllblueOhosHost;
  private abilityContext?: common.UIAbilityContext;

  getUniqueClassName(): string {
    return 'AllblueFlutterPlugin';
  }

  onAttachedToEngine(binding: FlutterPluginBinding): void {
    this.host = AllblueOhosHost.install(binding.getApplicationContext());
  }

  onDetachedFromEngine(binding: FlutterPluginBinding): void {
    this.onDetachedFromAbility();
    this.host = undefined;
  }

  onAttachedToAbility(binding: AbilityPluginBinding): void {
    const context = binding.getAbility().context;
    this.abilityContext = context;
    this.host?.setUiAbilityContext(context);
  }

  onDetachedFromAbility(): void {
    const context = this.abilityContext;
    if (context !== undefined) {
      this.host?.clearUiAbilityContext(context);
      this.abilityContext = undefined;
    }
  }
}
