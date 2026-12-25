import { Configuration, ConfigurationConstant, UIAbility } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';

export default class EntryAbility extends UIAbility {
  onCreate(): void {
    const isDark = this.context.config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    AppStorage.setOrCreate('currentColorMode', isDark ? 'dark' : 'light');
  }

  onConfigurationUpdate(newConfig: Configuration): void {
    const isDark = newConfig.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    AppStorage.setOrCreate('currentColorMode', isDark ? 'dark' : 'light');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    windowStage.loadContent('pages/Index', () => {});
  }

  onForeground(): void {
    AppStorage.setOrCreate('ironsideLifecycle', 'foreground');
  }

  onBackground(): void {
    AppStorage.setOrCreate('ironsideLifecycle', 'background');
  }
}
