// ArkTS-implemented tool registered on the ReAct agent as a callback tool.
//
// `getDeviceInfo` reads a snapshot of HarmonyOS device basics — bluetooth
// state, wi-fi connection, storage free/total, location switch (+ cached
// coordinates), device model/brand, battery — and returns it as a JSON
// string. The Rust side (`napi_callback_tool.rs` → `agentAddCallbackTool`) wraps
// this ArkTS function as a `Tool`; during the ReAct loop the agent calls it
// via the tsfn, and this callback runs on the ArkTS main thread.
//
// # The synchronous-return constraint
//
// `tool_call_js_cb` calls this function with `napi_call_function` and reads
// the returned napi_value IMMEDIATELY — so this function MUST return a JSON
// string synchronously. It cannot `await`. Therefore every reading API used
// here is a SYNCHRONOUS OHOS API:
//   - bluetooth.access.getState()          → BluetoothState (sync, no perm)
//   - wifiManager.isWifiActive()            → boolean        (sync, GET_WIFI_INFO)
//   - wifiManager.getLinkedInfoSync()       → WifiLinkedInfo (sync, GET_WIFI_INFO)
//   - statfs.getFreeSizeSync/getTotalSizeSync → bytes        (sync, no perm on sandbox)
//   - geoLocationManager.isLocationEnabled()→ boolean        (sync, no perm)
//   - deviceInfo.* / batteryInfo.*           → const          (sync, no perm)
//
// Only location *coordinates* are inherently async (getCurrentLocation is a
// Promise). Per the design, a background refresh task periodically calls it
// and caches the last fix + timestamp; the sync callback returns the cached
// value (or null + reason). Declaring LOCATION + APPROXIMATELY_LOCATION lets
// the refresh task read coords; runtime request happens in EntryAbility.
//
// Each category read is wrapped in its own try/catch so a denied/unsupported
// capability blanks only that field, never the whole snapshot.

import { hilog } from '@kit.PerformanceAnalysisKit';
import * as jiuwen from 'openjiuwen';
// ConnectivityKit: bluetooth.access + wifiManager (both default-export namespaces)
import { access, wifiManager } from '@kit.ConnectivityKit';
// LocationKit: geoLocationManager
import { geoLocationManager } from '@kit.LocationKit';
// CoreFileKit: statfs (note: the .d.ts namespace is `statfs`, not `statvfs`)
import { statfs } from '@kit.CoreFileKit';
// BasicServicesKit: deviceInfo + batteryInfo
import { deviceInfo, batteryInfo } from '@kit.BasicServicesKit';

const DOMAIN = 0x0000;
const TAG = 'JiuwenNapiChat';

/// Name the agent uses to call this tool (the ToolCard `name`).
export const DEVICE_INFO_TOOL_NAME: string = 'getDeviceInfo';

/// A cached location fix, populated by the background refresh task. Read
/// synchronously by the callback. `null` until the first successful fix.
interface CachedLocation {
  latitude: number;
  longitude: number;
  altitude: number;
  accuracy: number;
  /** epoch ms of the fix (Date.now is allowed in ArkTS). */
  tsMs: number;
}

let cachedLocation: CachedLocation | null = null;
let locationNote: string = '尚未定位'; // human reason for null coords
let refreshTimerId: number = -1;

/// The ToolCard JSON handed to `agentAddCallbackTool`. `input_params` is empty —
/// this tool takes no arguments; the agent just calls it. `description` is
/// what the LLM sees in tool_info, so it spells out what it returns and the
/// freshness caveat on coordinates.
function deviceInfoToolCard(): string {
  const card: Record<string, Object> = {};
  card['name'] = DEVICE_INFO_TOOL_NAME;
  card['id'] = DEVICE_INFO_TOOL_NAME;
  card['description'] =
    '读取本机（HarmonyOS）设备基本信息快照，返回 JSON。包含：蓝牙状态、WiFi连接(SSID/RSSI)、' +
    '存储剩余空间与总量、位置开关与缓存坐标(经纬度，可能有延迟或为空)、设备型号/品牌/系统版本、' +
    '电池电量与充电状态。无需参数。用户问"本机/设备状态/蓝牙/WiFi/存储/位置/电量/型号"等时调用。' +
    '坐标为后台缓存值，非实时；若为空说明尚未定位或权限/开关未开。';
  const params: Record<string, Object> = {};
  card['input_params'] = params;
  return JSON.stringify(card);
}

/// Map a `BluetoothState` (STATE_OFF=0 … STATE_BLE_TURNING_OFF=6) to a
/// readable Chinese label.
function bluetoothStateName(state: number): string {
  // access.BluetoothState enum: STATE_OFF=0, STATE_TURNING_ON=1, STATE_ON=2,
  // STATE_TURNING_OFF=3, STATE_BLE_TURNING_ON=4, STATE_BLE_ON=5,
  // STATE_BLE_TURNING_OFF=6.
  switch (state) {
    case 0: return '关闭(STATE_OFF)';
    case 1: return '开启中(STATE_TURNING_ON)';
    case 2: return '已开启(STATE_ON)';
    case 3: return '关闭中(STATE_TURNING_OFF)';
    case 4: return 'BLE开启中(STATE_BLE_TURNING_ON)';
    case 5: return 'BLE已开启(STATE_BLE_ON)';
    case 6: return 'BLE关闭中(STATE_BLE_TURNING_OFF)';
    default: return `未知状态(${state})`;
  }
}

/// The tool executor. `inputsJson` is the agent's call args (empty for this
/// tool). Returns a JSON string. Must be synchronous (see file header).
function deviceInfoCallback(inputsJson: string, storagePath: string): string {
  const result: Record<string, Object> = {};

  // ── Bluetooth state ──────────────────────────────────────────────────
  try {
    const state: access.BluetoothState = access.getState();
    const bt: Record<string, Object> = {};
    bt['state'] = bluetoothStateName(state as number);
    bt['raw'] = state as number;
    bt['on'] = (state === 2); // STATE_ON
    result['bluetooth'] = bt;
  } catch (e) {
    const err: Record<string, Object> = {};
    err['error'] = `${e instanceof Error ? e.message : String(e)}`;
    result['bluetooth'] = err;
  }

  // ── Wi-Fi ────────────────────────────────────────────────────────────
  try {
    const wifi: Record<string, Object> = {};
    wifi['active'] = wifiManager.isWifiActive();
    try {
      const linked: wifiManager.WifiLinkedInfo = wifiManager.getLinkedInfoSync();
      const conn: Record<string, Object> = {};
      // SSID from the OS is quoted ("ssid"); strip surrounding quotes.
      let ssid: string = linked.ssid;
      if (ssid.length >= 2 && ssid.startsWith('"') && ssid.endsWith('"')) {
        ssid = ssid.slice(1, -1);
      }
      conn['ssid'] = ssid;
      conn['bssid'] = linked.bssid;
      conn['rssi'] = linked.rssi; // dBm
      conn['band'] = linked.band; // 1=2.4G, 2=5G (typical)
      conn['frequency'] = linked.frequency;
      wifi['connected'] = conn;
    } catch (le) {
      const cerr: Record<string, Object> = {};
      cerr['error'] = `${le instanceof Error ? le.message : String(le)}`;
      wifi['connected'] = cerr;
    }
    result['wifi'] = wifi;
  } catch (e) {
    const err: Record<string, Object> = {};
    err['error'] = `${e instanceof Error ? e.message : String(e)}`;
    result['wifi'] = err;
  }

  // ── Storage free/total ───────────────────────────────────────────────
  try {
    const freeBytes: number = statfs.getFreeSizeSync(storagePath);
    const totalBytes: number = statfs.getTotalSizeSync(storagePath);
    const usedBytes: number = totalBytes - freeBytes;
    const storage: Record<string, Object> = {};
    storage['path'] = storagePath;
    storage['totalBytes'] = totalBytes;
    storage['freeBytes'] = freeBytes;
    storage['usedBytes'] = usedBytes;
    storage['totalMB'] = Math.round(totalBytes / (1024 * 1024));
    storage['freeMB'] = Math.round(freeBytes / (1024 * 1024));
    storage['usedPct'] = totalBytes > 0 ? Math.round((usedBytes / totalBytes) * 100) : 0;
    result['storage'] = storage;
  } catch (e) {
    const err: Record<string, Object> = {};
    err['path'] = storagePath;
    err['error'] = `${e instanceof Error ? e.message : String(e)}`;
    result['storage'] = err;
  }

  // ── Location switch + cached coords ─────────────────────────────────
  try {
    const loc: Record<string, Object> = {};
    loc['enabled'] = geoLocationManager.isLocationEnabled();
    if (cachedLocation !== null) {
      const c = cachedLocation;
      const coords: Record<string, Object> = {};
      coords['latitude'] = c.latitude;
      coords['longitude'] = c.longitude;
      coords['altitude'] = c.altitude;
      coords['accuracyM'] = c.accuracy;
      loc['coords'] = coords;
      // Age in seconds of the cached fix.
      const ageSec: number = Math.max(0, Math.round((Date.now() - c.tsMs) / 1000));
      loc['fixAgeSec'] = ageSec;
      loc['note'] = ageSec < 90 ? '缓存坐标，较新' : `缓存坐标，约${ageSec}秒前`;
    } else {
      // No fix yet: `coords` absent (Object-typed values can't be null);
      // `available=false` + the human reason tell the LLM why.
      loc['available'] = false;
      loc['note'] = locationNote;
    }
    result['location'] = loc;
  } catch (e) {
    const err: Record<string, Object> = {};
    err['error'] = `${e instanceof Error ? e.message : String(e)}`;
    result['location'] = err;
  }

  // ── Device model / brand / os ───────────────────────────────────────
  try {
    const dev: Record<string, Object> = {};
    dev['type'] = deviceInfo.deviceType; // phone/tablet/...
    dev['brand'] = deviceInfo.brand;
    dev['manufacture'] = deviceInfo.manufacture;
    dev['model'] = deviceInfo.productModel;
    dev['osFullName'] = deviceInfo.osFullName;
    result['device'] = dev;
  } catch (e) {
    const err: Record<string, Object> = {};
    err['error'] = `${e instanceof Error ? e.message : String(e)}`;
    result['device'] = err;
  }

  // ── Battery ──────────────────────────────────────────────────────────
  try {
    const bat: Record<string, Object> = {};
    bat['soc'] = batteryInfo.batterySOC; // 0-100 percent
    bat['chargingStatus'] = batteryInfo.chargingStatus; // enum
    bat['healthStatus'] = batteryInfo.healthStatus; // enum
    bat['pluggedType'] = batteryInfo.pluggedType; // enum
    bat['voltage'] = batteryInfo.voltage; // µV
    bat['temperature'] = batteryInfo.batteryTemperature; // 0.1℃
    bat['technology'] = batteryInfo.technology;
    result['battery'] = bat;
  } catch (e) {
    const err: Record<string, Object> = {};
    err['error'] = `${e instanceof Error ? e.message : String(e)}`;
    result['battery'] = err;
  }

  return JSON.stringify(result);
}

/// Register the `getDeviceInfo` callback tool on the agent. `storagePath`
/// (the app's filesDir) is captured here (where we still have access to the
/// component context) and closed over by the callback so it doesn't need a
/// context at call time.
///
/// Called from `Chat.aboutToAppear` after `configure`. `agentAddCallbackTool`
/// returns `"added_callback_getDeviceInfo"` on success.
export function registerDeviceInfoTool(agentId: string, storagePath: string): void {
  try {
    const cardJson: string = deviceInfoToolCard();
    jiuwen.agentAddCallbackTool(agentId, cardJson, (inputsJson: string): string => {
      return deviceInfoCallback(inputsJson, storagePath);
    });
    hilog.info(DOMAIN, TAG, 'agentAddCallbackTool -> added_callback_%{public}s', DEVICE_INFO_TOOL_NAME);
  } catch (e) {
    hilog.error(DOMAIN, TAG, 'registerDeviceInfoTool threw: %{public}s',
      `${e instanceof Error ? e.name + ': ' + e.message : String(e)}`);
  }
}

/// Start the background location-fix refresh. Runs on an interval (not on the
/// ReAct loop's main thread — the tool callback is the only thing that must
/// be fast). Each tick calls `getCurrentLocation` (async) and updates the
/// cache; any error (denied / switch off / timeout) is swallowed and just
/// sets a human `locationNote`. Idempotent.
export function startLocationRefresh(): void {
  if (refreshTimerId !== -1) {
    return; // already running
  }
  // First fix immediately, then every 30s.
  refreshOnce();
  refreshTimerId = setInterval(refreshOnce, 30000);
}

async function refreshOnce(): Promise<void> {
  try {
    if (!geoLocationManager.isLocationEnabled()) {
      locationNote = '位置开关未开启';
      return;
    }
    // SingleLocationRequest: fastest fix, 5s timeout.
    const req: geoLocationManager.SingleLocationRequest = {
      locatingPriority: geoLocationManager.LocatingPriority.PRIORITY_LOCATING_SPEED,
      locatingTimeoutMs: 5000,
    };
    const loc: geoLocationManager.Location = await geoLocationManager.getCurrentLocation(req);
    cachedLocation = {
      latitude: loc.latitude,
      longitude: loc.longitude,
      altitude: loc.altitude,
      accuracy: loc.accuracy,
      tsMs: Date.now(),
    };
    locationNote = '缓存坐标，较新';
    // hilog %{public}f can render oddly for floats; stringify for a readable log.
    hilog.info(DOMAIN, TAG, 'location fix: lat=%{public}s lon=%{public}s acc=%{public}s',
      `${loc.latitude}`, `${loc.longitude}`, `${loc.accuracy}`);
  } catch (e) {
    const msg: string = e instanceof Error ? `${e.name}: ${e.message}` : String(e);
    locationNote = `定位失败(${msg})`;
    // Don't clear a prior good fix on a single transient failure.
    hilog.warn(DOMAIN, TAG, 'location refresh failed (cached kept if any): %{public}s', msg);
  }
}
