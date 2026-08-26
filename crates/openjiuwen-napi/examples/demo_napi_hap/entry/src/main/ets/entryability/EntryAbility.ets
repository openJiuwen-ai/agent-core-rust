import { AbilityConstant, UIAbility, Want } from '@kit.AbilityKit';
import { abilityAccessCtrl, Permissions } from '@kit.AbilityKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { window } from '@kit.ArkUI';

const DOMAIN = 0x0000;
const TAG = 'JiuwenNapiChat';

export default class EntryAbility extends UIAbility {
  onCreate(want: Want, launchParam: AbilityConstant.LaunchParam): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'Ability onCreate');
  }

  onDestroy(): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'Ability onDestroy');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'Ability onWindowStageCreate');
    // Request the runtime-prompted location permissions up front (the device-
    // info tool's background cache reads coordinates via getCurrentLocation,
    // which needs APPROXIMATELY_LOCATION + LOCATION). GET_WIFI_INFO is a
    // normal permission (auto-granted, no prompt). Fire-and-forget: the tool
    // still works if denied (returns the location switch state + null coords).
    try {
      const mgr = abilityAccessCtrl.createAtManager();
      const perms: Array<Permissions> = [
        'ohos.permission.APPROXIMATELY_LOCATION',
        'ohos.permission.LOCATION',
      ];
      mgr.requestPermissionsFromUser(this.context, perms)
        .then((res) => {
          hilog.info(DOMAIN, TAG, 'perms request: %{public}s', JSON.stringify(res.authResults));
        })
        .catch((e: Error) => {
          hilog.warn(DOMAIN, TAG, 'perms request failed: %{public}s', `${e?.message ?? e}`);
        });
    } catch (e) {
      hilog.warn(DOMAIN, TAG, 'perms request threw: %{public}s', `${e instanceof Error ? e.message : String(e)}`);
    }
    windowStage.loadContent('pages/Chat', (err) => {
      if (err.code) {
        hilog.error(DOMAIN, TAG, 'Failed to load the content. Cause: %{public}s', JSON.stringify(err) ?? '');
        return;
      }
      hilog.info(DOMAIN, TAG, '%{public}s', 'Succeeded in loading the content.');
    });
  }

  onWindowStageDestroy(): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'Ability onWindowStageDestroy');
  }

  onForeground(): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'Ability onForeground');
  }

  onBackground(): void {
    hilog.info(DOMAIN, TAG, '%{public}s', 'Ability onBackground');
  }
}
