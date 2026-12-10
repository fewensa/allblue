import { common } from '@kit.AbilityKit';

export * from './types/Public';

export declare class AllblueOhosHost {
  private constructor();
  static initialize(context: common.Context): AllblueOhosHost;
  static install(context: common.Context): AllblueOhosHost;
  setUiAbilityContext(context?: common.UIAbilityContext): void;
  clearUiAbilityContext(context: common.UIAbilityContext): void;
}
