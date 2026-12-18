using System;
using System.Text;
using System.Text.RegularExpressions;
using System.Collections.Generic;
using System.IO;
using System.Diagnostics;
using System.Windows;
namespace TheseusStudio
{
internal sealed class Profile
{
    public string Id;
    public string Title;
    public string Subtitle;
    public string Resolution;
    public string DisplayMode;
    public string Upscaler;
    public string UpscalerMode;
    public string FrameGen;
    public string Sharpening;
    public string Rt;
    public string Exposure;
}

internal partial class StudioWindow : Window
{
    private readonly string AppDir = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
    private readonly string ExePath;
    private readonly string FsrPath;
    private readonly string XessPath;
    private readonly string DataDir;
    private string CacheDir;
    private readonly string LogsDir;
    private readonly string GameFile;
    private readonly bool LocalMode;
    private readonly string ConfigFile;

    private readonly List<Profile> _profiles = new List<Profile>();
    private string _selectedId = "4k", original;
    private Dictionary<string, string> legacy = new Dictionary<string, string>();
    private Dictionary<string, string[]> choices = new Dictionary<string, string[]>();
    public StudioWindow(string initialProfile)
    {
        ExePath = FirstExisting(Path.Combine(AppDir, "Theseus-Engine.exe"), Path.Combine(AppDir, "victory-amd-night-ev.exe"),
                                Path.Combine(AppDir, "victory-amd-night.exe"), Path.Combine(AppDir, "victory-amd.exe"));
        FsrPath = Path.Combine(AppDir, "fsr");
        XessPath = Path.Combine(AppDir, "xess");

        string parent = Directory.GetParent(AppDir) != null ? Directory.GetParent(AppDir).FullName : AppDir;
        string bench = Path.Combine(parent, "VICTORY-BOGDY-SOURCE", "bench-1729");
        LocalMode = Directory.Exists(Path.Combine(bench, "A1", "7952987A")) && File.Exists(ExePath);
        if (LocalMode)
        {
            DataDir = Path.Combine(bench, "A1");
            LogsDir = Path.Combine(bench, "logs");
            CacheDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                    "VIctoryBogdy", "bogdy-cache");
            GameFile = Path.Combine(AppDir, "game-folder.txt");
            ConfigFile = Path.Combine(AppDir, "launcher-config.ini");
        }
        else
        {
            DataDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                   "Victory-NightFix", "data");
            CacheDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                    "Victory-NightFix", "cache");
            LogsDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                   "Victory-NightFix", "logs");
            GameFile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                    "Victory-NightFix", "game-folder.txt");
            ConfigFile = Path.Combine(AppDir, "launcher-config.ini");
        }

        _profiles.Add(new Profile { Id = "4k", Title = "4K 极致", Subtitle = "3840 × 2160 · 最高画质档",
                                    Resolution = "3840x2160", DisplayMode = "borderless", Upscaler = "AMD FSR 4",
                                    UpscalerMode = "质量", FrameGen = "Intel XeSS 2×", Sharpening = "0.30",
                                    Rt = "Full 完整光追", Exposure = "跟随游戏内设置" });
        _profiles.Add(new Profile { Id = "2k", Title = "2K 标准", Subtitle = "2560 × 1440 · 推荐日常档",
                                    Resolution = "2560x1440", DisplayMode = "borderless", Upscaler = "AMD FSR 4",
                                    UpscalerMode = "质量", FrameGen = "Intel XeSS 2×", Sharpening = "0.30",
                                    Rt = "Full 完整光追", Exposure = "跟随游戏内设置" });
        _profiles.Add(new Profile { Id = "1080p", Title = "1080P 轻量", Subtitle = "1920 × 1080 · 更低显卡负载",
                                    Resolution = "1920x1080", DisplayMode = "borderless", Upscaler = "AMD FSR 4",
                                    UpscalerMode = "质量", FrameGen = "Intel XeSS 2×", Sharpening = "0.30",
                                    Rt = "Full 完整光追", Exposure = "跟随游戏内设置" });
        _profiles.Add(new Profile { Id = "custom", Title = "自定义档", Subtitle = "第四档 · 自由调整画面和曝光",
                                    Resolution = "3840x2160", DisplayMode = "borderless", Upscaler = "AMD FSR 4",
                                    UpscalerMode = "质量", FrameGen = "Intel XeSS 2×", Sharpening = "0.30",
                                    Rt = "Full 完整光追", Exposure = "+0.75" });

        InitFields();
        LoadConfig();
        ApplyCacheDir();
        if (!string.IsNullOrEmpty(initialProfile))
            _selectedId = initialProfile;
        _selectedId = CurrentProfile().Id;
        original = LoadProfile();
        InitUI();
    }
    private static string FirstExisting(params string[] paths)
    {
        foreach (string p in paths)
            if (File.Exists(p))
                return p;
        return paths.Length > 0 ? paths[0] : "";
    }

    private Profile CurrentProfile()
    {
        return _profiles.Find(delegate(Profile p) { return p.Id == _selectedId; }) ?? _profiles[0];
    }
    private string SettingsFile()
    {
        return Path.Combine(DataDir, "7952987A", "nightfix-" + CurrentProfile().Id + ".ini");
    }
    private static string Get(string text, string key)
    {
        var m = Regex.Matches(text, @"(?im)^[ \t]*" + Regex.Escape(key) + @"[ \t]*=[ \t]*([^;#\r\n]*)");
        return m.Count == 0 ? "default" : m[m.Count - 1].Groups[1].Value.Trim().ToLowerInvariant();
    }
    private static string Put(string text, string key, string val)
    {
        var r = new Regex(@"(?im)^([ \t]*" + Regex.Escape(key) + @"[ \t]*=[ \t]*)[^;#\r\n]*");
        if (!r.IsMatch(text))
            return text.TrimEnd('\r', '\n') + "\r\n" + key + " = " + val + "\r\n";
        return r.Replace(text, m => m.Groups[1].Value + val);
    }
    private string Change(string text, string key, string v)
    {
        if (key == "upscaler" && v.StartsWith("fsr"))
        {
            text = Put(text, "fsr_version", v == "fsr4" ? "4" : "3.1");
            v = "fsr";
        }
        if (key == "frame_generation" && v != "off")
        {
            text = Put(text, "frame_generator", v);
            v = "2x";
        }
        if (key == "upscaler" && v == "off")
            text = Put(text, "frame_generation", "off");
        return Put(text, key, v);
    }
    private string Seed(string text, bool migrate)
    {
        var p = CurrentProfile();
        string[] keys = { "resolution",
                          "display_mode",
                          "upscaler",
                          "upscaler_mode",
                          "upscaler_sharpening",
                          "exposure",
                          "ray_tracing",
                          "frame_generation",
                          "reflection_quality",
                          "ssro_sample_count",
                          "global_illumination_quality" };
        string[] old = { "resolution", "display", "upscaler", "mode", "sharpening", "exposure", "rt", "fg" };
        string[] vals = { p.Resolution,
                          "borderless",
                          "fsr4",
                          "quality",
                          "0.3",
                          Get(text, "exposure"),
                          "full",
                          "xess",
                          "high",
                          "8",
                          p.Id == "4k" ? "ultra" : "default" };
        if (vals[5] == "default")
            vals[5] = "0.0";
        for (int i = 0; i < keys.Length; i++)
        {
            string v;
            if (migrate && p.Id == "custom" && i < old.Length && legacy.TryGetValue("custom." + old[i], out v) &&
                Array.IndexOf(choices[keys[i]], v) >= 0)
                vals[i] = v;
            text = Change(text, keys[i], vals[i]);
        }
        return Put(text, "picture_mode", "default");
    }
    private void LoadConfig()
    {
        if (!File.Exists(ConfigFile))
            return;
        foreach (var line in File.ReadAllLines(ConfigFile))
        {
            int i = line.IndexOf('=');
            if (i > 0)
                legacy[line.Substring(0, i).Trim()] = line.Substring(i + 1).Trim();
        }
        if (legacy.ContainsKey("profile"))
            _selectedId = legacy["profile"];
    }
    private void ApplyCacheDir()
    {
        string v;
        if (legacy.TryGetValue("cache.dir", out v) && !string.IsNullOrWhiteSpace(v))
            CacheDir = v.Trim().Trim('"');
    }
    private static void WriteAtomic(string path, string text)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        var tmp = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            File.WriteAllText(tmp, text, new UTF8Encoding(false));
            if (File.Exists(path))
                File.Replace(tmp, path, null);
            else
                File.Move(tmp, path);
        }
        finally
        {
            if (File.Exists(tmp))
                File.Delete(tmp);
        }
    }
    private string LoadProfile()
    {
        var file = SettingsFile();
        if (File.Exists(file))
            return File.ReadAllText(file, new UTF8Encoding(false, true));
        var src = Path.Combine(Path.GetDirectoryName(file), "settings.ini");
        if (!File.Exists(src))
            src = Path.Combine(AppDir, "defaults", "settings.ini");
        return Seed(File.Exists(src)
                        ? File.ReadAllText(src)
                        : "[picture]\r\nlanguage = zh-CN\r\nmotion_blur = off\r\nframe_rate = unlimited\r\n",
                    true);
    }
    private string GetGameFolder()
    {
        try
        {
            if (File.Exists(GameFile))
            {
                string s = File.ReadAllText(GameFile).Trim().Trim('"');
                if (s.Length > 0)
                    return s;
            }
        }
        catch
        {
        }
        return "";
    }

    private bool ValidGameFolder(string folder)
    {
        try
        {
            return !string.IsNullOrEmpty(folder) && File.Exists(Path.Combine(folder, "game_scarlett_master.exe"));
        }
        catch
        {
            return false;
        }
    }

    private string GetSaveFolder()
    {
        string saves = Path.Combine(DataDir, "7952987A", "saves");
        string slot = Path.Combine(saves, "0009000000000001");
        return Directory.Exists(slot) ? slot : saves;
    }

    private void SetEnv(ProcessStartInfo psi, string key, string value)
    {
        if (value == null)
            psi.EnvironmentVariables.Remove(key);
        else
            psi.EnvironmentVariables[key] = value;
    }

    private void AddCommonEnv(ProcessStartInfo psi)
    {
        SetEnv(psi, "BOGDY_DATA_DIR", DataDir);
        SetEnv(psi, "BOGDY_NO_MODS", Pref("mods", "1") == "0" ? "1" : null);
        SetEnv(psi, "BOGDY_CACHE_DIR", CacheDir);
        SetEnv(psi, "BOGDY_GAME_DIR", GetGameFolder());
        SetEnv(psi, "BOGDY_FSR_PATH", FsrPath);
        SetEnv(psi, "BOGDY_XESS_PATH", XessPath);
        SetEnv(psi, "VICTORY_MAP_RESUME", "1");
        SetEnv(psi, "VICTORY_WINDOW_SYNC", "1");
        SetEnv(psi, "BOGDY_OWNED", "9PN4LLBR8RCH,9PLVSSH8849X");
        SetEnv(psi, "VICTORY_LAUNCHER_SWITCHES", "REVERB_BYPASS=0");
        SetEnv(psi, "VICTORY_KEEP_SETTINGS", "1");
        SetEnv(psi, "VICTORY_ULTRAWIDE", "auto");
        SetEnv(psi, "RUST_LOG", "info");
        SetEnv(psi, "BOGDY_COLD_SKIP", "1");
        SetEnv(psi, "BOGDY_ASYNC_RESIDENT", "0");
        SetEnv(psi, "BOGDY_CORE_THREADS", "main");
        SetEnv(psi, "BOGDY_D3D12_DRED", "0");
        SetEnv(psi, "BOGDY_ASYNC_COMPUTE", "0");
        SetEnv(psi, "BOGDY_DSTORAGE_PRIORITY", "above");
        SetEnv(psi, "BOGDY_DSTORAGE_STAGING_MB", "256");
        SetEnv(psi, "BOGDY_DSTORAGE_YIELD_MS", "4");
        SetEnv(psi, "BOGDY_FEED_QUEUES", "0");
        SetEnv(psi, "BOGDY_FSR_FG_PACING_TUNING", "1");
        SetEnv(psi, "BOGDY_FSR_FG_PROXY", "0");
        SetEnv(psi, "BOGDY_HOST_MAX_WAVE", "32");
        SetEnv(psi, "BOGDY_KEEP_DRAWN_PIPELINES", "1");
        SetEnv(psi, "BOGDY_KEPT_MIPS_MB", "2048");
        SetEnv(psi, "BOGDY_LOG", "info");
        SetEnv(psi, "BOGDY_OPT_FEED_UNLOCKED", "1");
        SetEnv(psi, "BOGDY_OPT_RELEASE_HELD", "1");
        SetEnv(psi, "BOGDY_OPT_VIEW_MIRROR", "1");
        // Phase 2: VRAM/residency and memory-pressure optimizations.
        SetEnv(psi, "BOGDY_RESIDENCY_PRIORITY", "1");
        SetEnv(psi, "BOGDY_RESIDENCY_TUNE", "1");
        SetEnv(psi, "BOGDY_PACK_COPIES", "1");
        SetEnv(psi, "BOGDY_MEMORY_SAVER", "auto");
        SetEnv(psi, "BOGDY_SMART_TRIM", "1");
        SetEnv(psi, "BOGDY_VIEW_RESIDENCY", "1");
        SetEnv(psi, "BOGDY_VIEW_UNSEEN_FRAMES", "60");
        SetEnv(psi, "BOGDY_VIEW_KEEP_LEVELS", "2");
        // Phase 3: CPU/D3D12 submission-path optimizations.
        SetEnv(psi, "BOGDY_FAST_HEAP_TABLES", "1");
        SetEnv(psi, "BOGDY_OPT_COPY_BATCH", "1");
        SetEnv(psi, "BOGDY_DESCRIPTOR_STRIPES", "2");
        SetEnv(psi, "BOGDY_PRELOAD_NO_DEPTH", "all");
        SetEnv(psi, "BOGDY_PRELOAD_THREADS", "4");
        SetEnv(psi, "BOGDY_PROMPTS", "auto");
        SetEnv(psi, "BOGDY_REVERB_BYPASS", "0");
        SetEnv(psi, "BOGDY_RT_HOLD_FRAMES", "60");
        SetEnv(psi, "BOGDY_SHADOW_SLABS", "0");
        SetEnv(psi, "BOGDY_SUBRENDER_WORKERS", "5");
        SetEnv(psi, "BOGDY_SUBMIT_AHEAD", "0");
        SetEnv(psi, "BOGDY_COPY_ON_GRAPHICS", "0");
        string shadowPack = Path.Combine(AppDir, "shader-night-studio");
        if (Directory.Exists(shadowPack) && Directory.GetFiles(shadowPack, "*.dxil").Length >= 86)
            SetEnv(psi, "BOGDY_SHADER_REPLACE", shadowPack);
        SetEnv(psi, "BOGDY_THIN_BOOST", "highest");
        SetEnv(psi, "BOGDY_THIN_REWRITE_BOOST", "1");
        SetEnv(psi, "BOGDY_THIN_SLOW_MS", "30");
        SetEnv(psi, "BOGDY_VRAM_TARGET_PCT", "88");
        SetEnv(psi, "BOGDY_WHOLE_GEOMETRY", "1");
        SetEnv(psi, "BOGDY_LANGUAGE", "zh-CN");
        SetEnv(psi, "BOGDY_XESS_REACTIVE", "1");
        SetEnv(psi, "BOGDY_XESS_FG", null);
        SetEnv(psi, "BOGDY_FRAME_GENERATOR_START", null);
        SetEnv(psi, "BOGDY_EXPOSURE", null);
        SetEnv(psi, "BOGDY_RESOLUTION", null);
        SetEnv(psi, "BOGDY_DISPLAY_MODE", null);
        SetEnv(psi, "VICTORY_F10_START", null);
    }

    private void AddProfileEnv(ProcessStartInfo psi)
    {
        SetEnv(psi, "VICTORY_NIGHTFIX_PROFILE", _selectedId);
        SetEnv(psi, "VICTORY_XEFG_ENHANCED", Pref("xefg." + _selectedId, "0") == "1" ? "1" : null);
        string fg = Val("frame_generation");
        bool proxy = fg == "fsrproxy";
        SetEnv(psi, "BOGDY_FSR_FG_PROXY", proxy ? "1" : "0");
        SetEnv(psi, "THESEUS_FSR_ASYNC", null);
        if (fg != "off" && fg != "default") SetEnv(psi, "BOGDY_SWAPCHAIN_WINDOW", "0");
        SetEnv(psi, "BOGDY_RESOLUTION", _selectedId == "custom" ? null : CurrentProfile().Resolution);
        SetEnv(psi, "BOGDY_DISPLAY_MODE", null);
        SetEnv(psi, "VICTORY_F10_START", null);
    }

    private ProcessStartInfo BuildStartInfo(string mode)
    {
        ProcessStartInfo psi = new ProcessStartInfo();
        psi.FileName = ExePath;
        psi.WorkingDirectory = AppDir;
        psi.UseShellExecute = false;
        psi.CreateNoWindow = true;
        psi.RedirectStandardOutput = true;
        psi.RedirectStandardError = true;
        psi.StandardOutputEncoding = Encoding.UTF8;
        psi.StandardErrorEncoding = Encoding.UTF8;
        string pjobs = Pref("prepare_jobs", "auto");
        int pjn;
        string pjArg = (int.TryParse(pjobs, out pjn) && pjn >= 1) ? (" --jobs " + pjn) : "";
        psi.Arguments = mode == "prepare" ? ("prepare" + pjArg)
                                          : "run \"" + Path.Combine(GetGameFolder(), "game_scarlett_master.exe") +
                                                "\" --execute --console series-x -- -skipToIIS";
        AddCommonEnv(psi);
        AddProfileEnv(psi);
        string fg = Val("frame_generation");
        if (mode == "run" && (fg == "xess3" || fg == "xess4")) {
            string folder = Path.Combine(AppDir, "XeSS-Multi");
            string mult = fg == "xess4" ? "4" : "3";
            foreach (var file in new[]{"Theseus-Engine.exe", "winmm.dll", @"OptiScaler\plugins\MFGUnlocker.asi", @"OptiScaler\libxell.dll", @"OptiScaler\libxess_fg.dll", "Theseus-"+mult+"x.ini"})
                if (!File.Exists(Path.Combine(folder,file))) throw new Exception("缺少 XeSS 多帧组件："+file+"。请重新解压完整包或切回原版 2×。");
            psi.FileName = Path.Combine(folder,"Theseus-Engine.exe");
            psi.WorkingDirectory = folder;
            SetEnv(psi,"BOGDY_XESS_PATH",Path.Combine(folder,"xess"));
            SetEnv(psi,"BOGDY_XESS_FG",mult);
            SetEnv(psi,"VICTORY_XEFG_ENHANCED","1");
            SetEnv(psi,"BOGDY_MODS_DIR",Path.Combine(AppDir,"mods"));
        {
            string hap = Pref("haptics", "20");
            if (hap == "off") { SetEnv(psi, "BOGDY_DS_HAPTICS", "0"); }
            else { SetEnv(psi, "BOGDY_DS_HAPTICS", "1"); SetEnv(psi, "BOGDY_HAPTICS_GAIN_DB", hap); }
        }
        }
        if (mode == "run" && File.Exists(Path.Combine(CacheDir,"pipelines","drawn-pipelines.txt"))) {
            SetEnv(psi, "BOGDY_LAZY_PIPELINES", "1");
            SetEnv(psi, "BOGDY_LAZY_DRAWN_REPLAY", "1");
        }
        if (mode == "run" && timing)
            SetEnv(psi, "BOGDY_CARD_TIMES", "1");
        return psi;
    }

    private bool CheckNoRunning()
    {
        string[] names = new string[] { "Theseus-Engine", "victory-amd-night-ev", "victory-amd-night", "victory-amd", "victory-amd-zh",
                                        "game_scarlett_master" };
        foreach (string n in names)
        {
            try
            {
                if (Process.GetProcessesByName(n).Length > 0)
                    return false;
            }
            catch
            {
            }
        }
        return true;
    }

    public void DumpPlan(string path)
    {
        ProcessStartInfo psi = BuildStartInfo("run");
        StringBuilder sb = new StringBuilder();
        sb.AppendLine("engine=" + psi.FileName);
        sb.AppendLine("settings=" + SettingsFile());
        sb.AppendLine("mode=" + Get(original, "upscaler_mode"));
        sb.AppendLine("GI=" + Get(original, "global_illumination_quality"));
        sb.AppendLine("arguments=" + psi.Arguments);
        List<string> keys = new List<string>();
        foreach (string k in psi.EnvironmentVariables.Keys)
            if (k.StartsWith("BOGDY_") || k.StartsWith("VICTORY_") || k.StartsWith("THESEUS_") || k == "RUST_LOG")
                keys.Add(k);
        keys.Sort(StringComparer.OrdinalIgnoreCase);
        foreach (string k in keys)
            sb.AppendLine(k + "=" + psi.EnvironmentVariables[k]);
        File.WriteAllText(path, sb.ToString(), new UTF8Encoding(false));
    }

    public bool VerifyPaths(string logPath)
    {
        StringBuilder sb = new StringBuilder();
        sb.AppendLine("exe=" + ExePath + " exists=" + File.Exists(ExePath));
        sb.AppendLine("game=" + GetGameFolder() + " valid=" + ValidGameFolder(GetGameFolder()));
        sb.AppendLine("data=" + DataDir);
        sb.AppendLine("cache=" + CacheDir);
        sb.AppendLine("logs=" + LogsDir);
        sb.AppendLine("save=" + GetSaveFolder());
        sb.AppendLine("local_mode=" + LocalMode);
        sb.AppendLine("profile=" + _selectedId);
        bool ok = File.Exists(ExePath) && ValidGameFolder(GetGameFolder());
        sb.AppendLine("result=" + (ok ? "OK" : "FAILED"));
        if (!string.IsNullOrEmpty(logPath))
            File.WriteAllText(logPath, sb.ToString(), new UTF8Encoding(false));
        return ok;
    }

    void InitFields()
    {
        Field("resolution", "输出分辨率",
              "3840x2160|2560x1440|1920x1080|3440x1440|3840x1600|2560x1600|2560x1080|1920x1200|1280x720|5120x1440|" +
                  "3840x2400|1680x1050|1664x936|1280x800",
              null);
        Field("display_mode", "显示模式", "borderless|windowed|fullscreen", "无边框全屏|窗口|全屏");
        Field("upscaler", "超分辨率", "fsr4|fsr31|xess|off", "AMD FSR 4|AMD FSR 3.1|Intel XeSS|游戏默认");
        Field("upscaler_mode", "超分档位", "quality|balanced|performance|ultra quality|ultra performance|native",
              "质量|均衡|性能|超高质量|超级性能|原生");
        Field("frame_generation", "帧生成", "xess|xessplus|xess3|xess4|fsr|fsrproxy|off", "Intel XeSS 2×|XeSS 增强 2×（实验）|XeSS 3× · OptiScaler|XeSS 4× · OptiScaler|AMD FSR 2×|FSR 2× · AMD 调度|关闭");
        Field("ray_tracing", "光线追踪", "full|lite|off", "完整|轻量|关闭");
        Field("global_illumination_quality", "全局光照 / 反射精度", "default|low|medium|high|ultra",
              "游戏默认|低|中|高|极高 · 全分辨率反射");
        Field("reflection_quality", "反射质量 · 重启生效", "default|low|medium|high|ultra", "游戏默认|低|中|高|极高");
        Field("ssro_sample_count", "屏幕空间采样", "default|1|2|4|8", "游戏默认|1 次|2 次|4 次|8 次");
        Field("upscaler_sharpening", "锐化", "off|0.1|0.2|0.3|0.4|0.5|0.6|0.7|0.8|0.9|1",
              "关闭|0.1|0.2|0.3|0.4|0.5|0.6|0.7|0.8|0.9|1");
        Field("exposure", "曝光补偿 EV", "-2.0|-1.5|-1.0|-0.75|-0.5|-0.25|0.0|+0.25|+0.5|+0.75|+1.0|+1.5|+2.0", null);
    }
}
}