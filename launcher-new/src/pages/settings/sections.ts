import { keybindGroups, settingsTabs } from '../../controls'
import type { Definition, SettingsTab } from '../../types'

export type Section = { id: SettingsTab; label: string; keys: string[] }

export const parents: Partial<Record<SettingsTab, SettingsTab>> = {
  keybinds: 'controls', experimental: 'advanced', version: 'launcher',
}

export type Group = [string, string[]]
export const groups: Partial<Record<SettingsTab, Group[]>> = {
  graphics: [
    ['Preset', ['preset', 'console']],
    ['Image quality', ['upscaler', 'upscaler_mode', 'upscaler_sharpener', 'upscaler_sharpening']],
    ['Ray tracing & lighting', ['ray_tracing', 'host_ray_tracing', 'global_illumination_quality', 'reflection_quality', 'ssro_sample_count', 'exposure']],
    ['Frame generation', ['frame_generation', 'frame_generator']],
    ['Performance', ['antilag2', 'antilag2_max_fps', 'fps_mode', 'picture_mode', 'fsr_version', 'fsr_hudless', 'anisotropy']],
    ['Detail', ['texture_detail', 'draw_scale', 'crowd_density', 'traffic_density']],
    ['Effects', ['motion_blur', 'depth_of_field', 'color_filter', 'vignette', 'aim_vignette', 'dark_edges', 'heat_haze', 'weatherFix', 'leonidaCue']],
  ],
  display: [
    ['Screen', ['display_mode', 'aspectRatio', 'resolution', 'ultrawide', 'vsync', 'frame_rate']],
    ['Brightness and HDR', ['gamma', 'hdr', 'hdr_peak_brightness', 'hdr_paper_white', 'hdr_black_level', 'hdr_brightness']],
    ['Overlays', ['perfOverlay', 'panel_scale', 'perf_alerts', 'hidePipelineBanner']],
  ],
  controls: [
    ['Mouse', ['nativeAim', 'aimSensitivity', 'sensitivity', 'invertY', 'menuMouse', 'wheelWeaponSwitch']],
    ['Keyboard', ['keybinds', 'prompts', 'nativeActions', 'autoPadLayout', 'keyboardDriving', 'vehicleAutoCenter', 'sprintMode']],
    ['Controller', [
      'dsInput', 'dsTriggers', 'dsTriggerStrengthLeft', 'dsTriggerStrengthRight', 'dsTriggerRumble',
      'dsFullPower', 'dsHaptics', 'dsHapticsGainDb', 'dsHapticsPs5Layers', 'dsHapticsBand',
      'dsSpeaker', 'dsSpeakerGainDb', 'dsPoliceRadio', 'dsLightbar', 'dsLightbarIdle',
      'dsCreate', 'dsTouchpad', 'dsPs5Drive', 'dsSpeedLimiter',
      'left_stick_sensitivity', 'left_stick_curve', 'right_stick_sensitivity', 'right_stick_curve',
    ]],
  ],
  game: [
    ['General', ['gameLanguage', 'skipIntro', 'autoMinimize']],
    ['Camera', ['first_person', 'first_person_fov']],
    ['Owned content', ['ultimateEdition', 'viceCityPack']],
  ],
  launcher: [
    ['Appearance', ['language', 'uiScale', 'theme', 'palette']],
    ['Behavior', ['autoMinimize', 'rememberWindowState', 'desktopShortcut', 'version']],
    ['Folders', ['gameDir', 'engineExe', 'dataDir', 'cacheDir', 'bindings']],
  ],
  advanced: [
    ['Rendering', ['scaling_mode', 'taa', 'motion_blur_scale', 'motion_blur_limit']],
    ['Performance', ['asyncCompute', 'subrenderWorkers', 'prepareMode', 'lazyPipelines', 'gpuCrashDiagnostics']],
    ['Memory', ['cardBudget', 'streamBudget', 'keptMipsMb', 'mipBias', 'dstorageCacheGb', 'vram_target', 'kept_mips', 'inflate_cache']],
    ['Presentation', ['allowTearing', 'sync_interval']],
    ['Overrides', ['experimental', 'shaderReplace', 'driverProfile']],
  ],
}

export function settingsSections(definitions: Iterable<Definition>, overrides: readonly string[] = []): Section[] {
  const sections = settingsTabs.map(tab => {
    const keys = groups[tab.id]!.flatMap(([, keys]) => keys)
    if (tab.id === 'launcher') keys.push(...overrides.map(id => 'runner-' + id))
    return { ...tab, keys }
  })
  return [...sections,
    { id: 'keybinds', label: 'Key bindings', keys: keybindGroups.flatMap(group => group.actions.map(action => action.key)) },
    { id: 'experimental', label: 'Engine overrides', keys: [...definitions].filter(def => def.advanced).map(def => def.key) },
    { id: 'version', label: 'Version', keys: [] },
  ]
}

// Only When::Start settings must wait for another launch. When::Reset
// settings can also take effect when the game recreates its renderer.
export const startOnly = new Set([
  'resolution', 'hdr', 'depth_of_field', 'vignette', 'aim_vignette', 'dark_edges',
  'heat_haze', 'reflection_quality', 'prompts',
  // Theseus 2.0: restored 1.x switches applied at the next launch.
  'anisotropy', 'dlss_preset', 'ds_haptics', 'ds_lightbar', 'ds_triggers', 'fps_mode',
  'fsr_hudless', 'fsr_version', 'host_ray_tracing', 'inflate_cache', 'kept_mips',
  'nvapi_cvv', 'picture_mode', 'ray_tracing', 'skip_intro', 'ultrawide', 'vram_target',
  'vsync', 'weather_fix',
])
