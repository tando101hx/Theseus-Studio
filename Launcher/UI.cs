using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Diagnostics;
using System.Globalization;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using System.IO.Compression;
using Path = System.IO.Path;
using Forms = System.Windows.Forms;
namespace TheseusStudio
{
internal partial class StudioWindow
{
    readonly Dictionary<string, string[]> captions = new Dictionary<string, string[]>();
    readonly List<string> keys = new List<string>();
    void Field(string k, string name, string vals, string labels)
    {
        keys.Add(k);
        choices[k] = vals.Split('|');
        captions[k] = new[] { name }.Concat((labels ?? vals).Split('|')).ToArray();
    }
    string Val(string k)
    {
        string v = Get(original, k);
        if (k == "resolution" && _selectedId != "custom")
            return CurrentProfile().Resolution;
        if (k == "upscaler" && v == "fsr")
            return Get(original, "fsr_version") == "3.1" ? "fsr31" : "fsr4";
        if (k == "frame_generation" && v == "2x")
        {
            string engine = Get(original,"frame_generator"), mode = Pref("xefg." + _selectedId, "0");
            if (engine == "fsr" && (mode == "fsrproxy")) return mode;
            if (engine == "xess" && (mode == "xess3" || mode == "xess4")) return mode;
            return engine == "xess" && mode == "1" ? "xessplus" : engine;
        }
        return v;
    }
    string LabelOf(string k)
    {
        string v = Val(k);
        int i = Array.IndexOf(choices[k], v);
        return i < 0 ? (v == "default" ? "游戏默认" : v) : captions[k][i + 1];
    }
    static SolidColorBrush B(string c)
    {
        return new SolidColorBrush((Color)ColorConverter.ConvertFromString(c));
    }
    string accent, wall;
    bool mini, timing;
    int page;
    Process child;
    string action = "", notice = "";
    string lastLog;
    TextBlock status;
    TextBlock teleFps, teleMs, teleTime;
    StackPanel body;
    DispatcherTimer pulse;
    DateTime began;
    volatile string progress = "";
    const string bg = "#0A0A0A", card = "#161616", muted = "#A8A8A8", white = "#FFFFFF";
    string Pref(string key, string fallback)
    {
        string v;
        return legacy.TryGetValue("studio." + key, out v) ? v : fallback;
    }
    void SavePrefs()
    {
        string t = File.Exists(ConfigFile) ? File.ReadAllText(ConfigFile) : "";
        t = Put(t, "profile", _selectedId);
        foreach (var x in new[] { "theme=" + accent.TrimStart('#'),
                                  "wall=" + Convert.ToBase64String(Encoding.UTF8.GetBytes(wall)),
                                  "mini=" + (mini ? 1 : 0) })
        {
            int i = x.IndexOf('=');
            t = Put(t, "studio." + x.Substring(0, i), x.Substring(i + 1));
        }
        WriteAtomic(ConfigFile, t);
    }
    void InitUI()
    {
        accent = "#" + Pref("theme", "FFFFFF");
        if (!Regex.IsMatch(accent, "^#[A-Fa-f0-9]{6}$"))
            accent = "#FFFFFF";
        wall = "";
        try
        {
            wall = Encoding.UTF8.GetString(Convert.FromBase64String(Pref("wall", "")));
        }
        catch
        {
        }
        mini = Pref("mini", "1") == "1";
        Title = "Theseus  /  游戏启动器";
        PreviewKeyDown += (s, e) =>
        {
            if (_kbCapture == null)
                return;
            e.Handled = true;
            if (e.Key == System.Windows.Input.Key.Escape)
            {
                if (_kbCaptureBtn != null) _kbCaptureBtn.Content = _kbVal[_kbCapture];
                _kbCapture = null; _kbCaptureBtn = null;
                return;
            }
            string token = KbToken(e.Key);
            if (token == null)
                return;
            _kbVal[_kbCapture] = token;
            if (_kbCaptureBtn != null) _kbCaptureBtn.Content = token;
            _kbCapture = null; _kbCaptureBtn = null;
        };
        Width = Math.Min(1080, SystemParameters.WorkArea.Width);
        Height = Math.Min(756, SystemParameters.WorkArea.Height);
        MinWidth = 750;
        MinHeight = 540;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        FontFamily = new FontFamily("Consolas, Microsoft YaHei UI");
        Background = B(bg);
        Foreground = B(white);
        UseLayoutRounding = true;
        Closing += (s, e) =>
        {
            if (child != null)
            {
                e.Cancel = true;
                WindowState = WindowState.Minimized;
            }
        };
        pulse = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(600) };
        pulse.Tick += delegate
        {
            Tick();
        };
        Render();
    }
    static TextBlock T(string s, double size = 14, string color = white, bool bold = false)
    {
        return new TextBlock { Text = s,
                               FontSize = size,
                               Foreground = B(color),
                               FontWeight = bold ? FontWeights.SemiBold : FontWeights.Normal,
                               TextWrapping = TextWrapping.Wrap,
                               VerticalAlignment = VerticalAlignment.Center };
    }
    static StackPanel Row()
    {
        return new StackPanel { Orientation = Orientation.Horizontal };
    }
    static Border Box(UIElement c, string color = card, int pad = 16)
    {
        return new Border { Child = c, Background = B(color), Padding = new Thickness(pad),
                            CornerRadius = new CornerRadius(2), Margin = new Thickness(0, 0, 0, 14) };
    }
    static void Add(Panel p, FrameworkElement c, double top = 0)
    {
        if (top != 0)
            c.Margin = new Thickness(0, top, 0, 0);
        p.Children.Add(c);
    }
    static void Guard(Action fn)
    {
        try
        {
            fn();
        }
        catch (Exception e)
        {
            MessageBox.Show(e.Message, "Theseus · 操作未完成");
        }
    }
    Button Btn(string name, Action click, double w = 0, bool active = false, int h = 40)
    {
        var b = new Button { Content = name,
                             Foreground = B(active ? bg : white),
                             Background = B(active ? accent : "#1E1E1E"),
                             Height = h,
                             FontSize = 14,
                             FontWeight = FontWeights.SemiBold,
                             Cursor = System.Windows.Input.Cursors.Hand,
                             Margin = new Thickness(0, 0, 8, 0),
                             Padding = new Thickness(10, 0, 10, 0) };
        if (w > 0)
            b.Width = w;
        var border = new FrameworkElementFactory(typeof(Border));
        border.SetValue(Border.CornerRadiusProperty, new CornerRadius(2));
        border.SetValue(Border.BackgroundProperty, new TemplateBindingExtension(Control.BackgroundProperty));
        border.SetValue(Border.PaddingProperty, new TemplateBindingExtension(Control.PaddingProperty));
        var pres = new FrameworkElementFactory(typeof(ContentPresenter));
        pres.SetValue(FrameworkElement.VerticalAlignmentProperty, VerticalAlignment.Center);
        pres.SetValue(FrameworkElement.HorizontalAlignmentProperty, HorizontalAlignment.Center);
        border.AppendChild(pres);
        b.Template = new ControlTemplate(typeof(Button)) { VisualTree = border };
        b.MouseEnter += delegate
        {
            b.BeginAnimation(UIElement.OpacityProperty, new System.Windows.Media.Animation.DoubleAnimation(.70, TimeSpan.FromMilliseconds(110)) { EasingFunction = new System.Windows.Media.Animation.CubicEase { EasingMode = System.Windows.Media.Animation.EasingMode.EaseOut } });
        };
        b.MouseLeave += delegate
        {
            b.BeginAnimation(UIElement.OpacityProperty, new System.Windows.Media.Animation.DoubleAnimation(1, TimeSpan.FromMilliseconds(180)) { EasingFunction = new System.Windows.Media.Animation.CubicEase { EasingMode = System.Windows.Media.Animation.EasingMode.EaseOut } });
        };
        b.Click += delegate
        {
            Guard(click);
        };
        return b;
    }
    string[] pages = { "启动中心", "画面设置", "性能分析", "文件管理", "MOD 管理", "键位设置", "运行环境" };
    void Go(int n)
    {
        page = n;
        Render();
    }
    void Render()
    {
        var root = new DockPanel { Background = B(bg) };
        var rail = new DockPanel { Width = 182, Background = B("#0D0D0D"), Margin = new Thickness(0) };
        var railFrame = new Border { Child = rail, BorderBrush = B("#262626"), BorderThickness = new Thickness(0, 0, 1, 0) };
        DockPanel.SetDock(railFrame, Dock.Left);
        root.Children.Add(railFrame);
        var foot = new StackPanel { Margin = new Thickness(20, 10, 10, 24) };
        DockPanel.SetDock(foot, Dock.Bottom);
        Add(foot, T("F9   性能面板", 13, muted));
        Add(foot, T("F10  游戏设置", 13, muted), 8);
        Add(foot, T("THESEUS   /   1.0", 12, accent, true), 20);
        rail.Children.Add(foot);
        var nav = new StackPanel { Margin = new Thickness(16, 24, 8, 4) };
        rail.Children.Add(nav);
        Add(nav, T("  THESEUS", 24, white, true));
        Add(nav, T("    S T U D I O", 12, accent, true), 2);
        Add(nav, T("   工作区", 12, muted), 19);
        for (int i = 0; i < pages.Length; i++)
        {
            int j = i;
            var b = Btn((i + 1).ToString("00") + "     " + pages[i], () => Go(j), 150, i == page, 46);
            if (i != page)
                b.Background = Brushes.Transparent;
            Add(nav, b, 4);
        }
        var main = new DockPanel { Margin = new Thickness(26, 18, 18, 14) };
        root.Children.Add(main);
        var bar = new DockPanel { Margin = new Thickness(0, 12, 0, 0) };
        DockPanel.SetDock(bar, Dock.Bottom);
        main.Children.Add(bar);
        var controls = Row();
        DockPanel.SetDock(controls, Dock.Right);
        bar.Children.Add(controls);
        if (child == null)
        {
            Add(controls, Btn("预热着色器", () => Start("prepare"), 122, false, 48));
            Add(controls, Btn("▶    启动游戏", () => Start("run"), 166, true, 48));
        }
        else if (action == "run")
        {
            var exit = Btn("退出游戏", ExitGame, 142, false, 48);
            exit.Background = B("#3A3A3A");
            Add(controls, exit);
        }
        else
            Add(controls, T("正在准备着色器…", 15, accent));
            Add(controls, Btn("取消预热", CancelPrepare, 112, false, 48));
        status = T("", 13, muted);
        bar.Children.Add(status);
        Tick();
        var scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                                        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
        main.Children.Add(scroll);
        body = new StackPanel { Margin = new Thickness(0, 0, 8, 0) };
        scroll.Content = body;
        var top = new DockPanel { Margin = new Thickness(0, 4, 0, 18) };
        Add(body, top);
        var badge = T(child != null                      ? "●   运行中"
                      : ValidGameFolder(GetGameFolder()) ? "●   游戏目录已就绪"
                                                         : "○   待选择游戏目录",
                      13, accent, true);
        DockPanel.SetDock(badge, Dock.Right);
        top.Children.Add(badge);
        top.Children.Add(T(pages[page], 23, white, true));
        if (page == 0)
            Home();
        if (page == 1)
            GraphicsPage();
        if (page == 2)
            Report();
        if (page == 3)
            FilesPage();
        if (page == 4) ModsPage();
        if (page == 5) KeybindsPage();
        if (page == 6) RuntimesPage();
        Content = root;
        root.Opacity = 0;
        var slide = new System.Windows.Media.TranslateTransform(16, 0);
        root.RenderTransform = slide;
        root.BeginAnimation(UIElement.OpacityProperty, new System.Windows.Media.Animation.DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(210)) { EasingFunction = new System.Windows.Media.Animation.CubicEase { EasingMode = System.Windows.Media.Animation.EasingMode.EaseOut } });
        slide.BeginAnimation(System.Windows.Media.TranslateTransform.XProperty, new System.Windows.Media.Animation.DoubleAnimation(16, 0, TimeSpan.FromMilliseconds(240)) { EasingFunction = new System.Windows.Media.Animation.CubicEase { EasingMode = System.Windows.Media.Animation.EasingMode.EaseOut } });
    }
    void Tick()
    {
        if (status == null)
            return;
        if (teleFps != null)
        {
            double f = 0;
            var m = Regex.Match(progress ?? "", @"([0-9.]+) 基础 FPS");
            bool running = child != null && action == "run";
            teleFps.Text = m.Success ? m.Groups[1].Value : (running ? "…" : "—");
            teleMs.Text = m.Success && double.TryParse(m.Groups[1].Value, out f) && f > 0 ? (1000.0 / f).ToString("F1") + " ms" : "—";
            teleTime.Text = child != null ? (DateTime.Now - began).ToString(@"hh\:mm\:ss") : "00:00";
        }
        status.Text =
            child == null
                ? (notice == "" ? CurrentProfile().Title + "   ·   " + LabelOf("upscaler_mode") + "   /   " + "独立配置"
                                : notice)
                : (action == "run" ? "游戏运行中   " : "正在预热   ") + (DateTime.Now - began).ToString(@"hh\:mm\:ss") +
                      "    " + progress;
    }
    void Profiles()
    {
        var tabs = new UniformGrid { Columns = 4, Margin = new Thickness(0, 0, -8, 16) };
        foreach (var p in _profiles)
        {
            var pp = p;
            var b = Btn(p.Title,
                        () =>
                        {
                            Idle();
                            _selectedId = pp.Id;
                            original = LoadProfile();
                            notice = "";
                            SavePrefs();
                            Render();
                        },
                        0, p.Id == _selectedId, 44);
            b.IsEnabled = child == null;
            tabs.Children.Add(b);
        }
        Add(body, tabs);
    }
    void Idle()
    {
        if (child != null || !CheckNoRunning())
            throw new Exception("请先退出游戏或等待预热完成。");
    }
    void Home()
    {
        var hero = new Grid { Height = 196, ClipToBounds = true, Background = B("#000000") };
        hero.Children.Add(new Border { BorderBrush = B("#FFFFFF"), BorderThickness = new Thickness(0, 0, 0, 1), VerticalAlignment = VerticalAlignment.Bottom });
        var text = new StackPanel { Margin = new Thickness(26, 34, 8, 0), HorizontalAlignment = HorizontalAlignment.Left };        hero.Children.Add(text);
        Add(text, T("T H E S E U S   /   01", 12, accent, true));
        Add(text, T(CurrentProfile().Title, 36, white, true), 9);
        Add(text, T(LabelOf("resolution").Replace("x", " × ") + "    ·    " + LabelOf("display_mode"), 15), 5);
        Add(text, Btn("调整画面    →", () => Go(1), 135), 22);
        Add(body, Box(hero, card, 0));
        var tele = new UniformGrid { Columns = 3, Margin = new Thickness(0, 0, -10, 0) };
        teleFps = T("—", 20, white, true);
        teleMs = T("—", 20, white, true);
        teleTime = T("00:00", 20, white, true);
        var cA = new StackPanel(); Add(cA, T("基础 FPS", 12, muted)); Add(cA, teleFps, 4);
        var cB = new StackPanel(); Add(cB, T("帧时间", 12, muted)); Add(cB, teleMs, 4);
        var cC = new StackPanel(); Add(cC, T("已运行", 12, muted)); Add(cC, teleTime, 4);
        foreach (var c in new[] { cA, cB, cC }) { var tile = Box(c); tile.Margin = new Thickness(0, 0, 10, 14); tele.Children.Add(tile); }
        Add(body, tele);
        Profiles();
        var stats = new UniformGrid { Columns = 3, Margin = new Thickness(0, 0, -10, 0) };
        foreach (var pair in new[] { new[] { "超分辨率", LabelOf("upscaler") + " · " + LabelOf("upscaler_mode") },
                                     new[] { "帧生成", LabelOf("frame_generation") },
                                     new[] { "全局光照", LabelOf("global_illumination_quality") } })
        {
            var c = new StackPanel();
            Add(c, T(pair[0], 12, muted));
            Add(c, T(pair[1], 16, white, true), 7);
            var tile = Box(c);
            tile.Margin = new Thickness(0, 0, 10, 14);
            stats.Children.Add(tile);
        }
        Add(body, stats);
        var recent = Latest();
        var row = new DockPanel();
        var detail = Btn("查看曲线  →", () => Go(2), 126);
        DockPanel.SetDock(detail, Dock.Right);
        row.Children.Add(detail);
        var desc = new StackPanel();
        Add(desc, T("最近一次大世界记录", 13, muted));
        Add(desc, T(recent == null ? "暂无记录" : recent.Summary(), 16, white, true), 5);
        row.Children.Add(desc);
        Add(body, Box(row));
        if (!ValidGameFolder(GetGameFolder()))
            Add(body, Btn("选择游戏目录", ChooseGame, 160, true));
        else
        {
            var quick = new UniformGrid { Columns = 4, Margin = new Thickness(0, 2, -8, 0) };
            Add(quick, Btn("备份存档", Backup));
            Add(quick, Btn("打开存档", () => Open(GetSaveFolder())));
            Add(quick, Btn("打开日志", () => Open(LogsDir)));
            Add(quick, Btn("键位设置", () => Go(5)));
            Add(body, quick);
        }
    }
    void Commit(string next)
    {
        Idle();
        if (original != LoadProfile())
        {
            original = LoadProfile();
            Render();
            throw new Exception("检测到外部更改，已重新读取，请确认后再修改。");
        }
        WriteAtomic(SettingsFile(), next);
        original = next;
        notice = "已保存到 " + CurrentProfile().Title;
        Render();
    }
    const string OffSuffix = ".nightfix-off";
    static bool IsPlugin(string name)
    {
        return name.EndsWith(".asi", StringComparison.OrdinalIgnoreCase) || name.EndsWith(".dll", StringComparison.OrdinalIgnoreCase);
    }
    void ModRow(string title, string hint, bool on, bool allowed, Action change)
    {
        var line = new DockPanel { Margin = new Thickness(16, 13, 8, 13) };
        var toggle = Btn(on ? "●   已开启" : "○   已关闭", change, 114, on, 40);
        toggle.IsEnabled = allowed && child == null;
        toggle.ToolTip = on ? "点击关闭" : "点击开启";
        DockPanel.SetDock(toggle, Dock.Right); line.Children.Add(toggle);
        var labels = new StackPanel(); Add(labels, T(title, 16, white, true)); Add(labels, T(hint, 13, muted), 5); line.Children.Add(labels);
        Add(body, new Border { Background = B(card), CornerRadius = new CornerRadius(2), Child = line }, 10);
    }
    void ModsPage()
    {
        string dir = Path.Combine(AppDir, "mods");
        bool master = Pref("mods", "1") != "0";
        Add(body,T("所有画质档共享  ·  自动保存，下次启动游戏生效。",14,muted));
        ModRow("加载游戏 MOD", "关闭后跳过全部插件，保留各插件的开关状态。",master,true,()=>{
            Idle(); string v = master ? "0" : "1";
            WriteAtomic(ConfigFile, Put(File.Exists(ConfigFile) ? File.ReadAllText(ConfigFile) : "", "studio.mods", v));
            legacy["studio.mods"] = v; Render();
        });
        Section(master ? "已安装插件" : "已暂停加载  ·  以下为保存的状态");
        bool hasHook = File.Exists(Path.Combine(dir, "ViceHook.dll"));
        bool hasAsi = Directory.Exists(dir) && Directory.GetFiles(dir, "*.asi", SearchOption.AllDirectories).Length > 0;
        if (hasAsi && !hasHook)
            Add(body, T("警告：MOD 文件夹里有 .asi 插件但缺少 ViceHook.dll —— .asi 必须由 ViceHook 加载才能生效（“只显示界面、功能不生效”多半就是缺它，或把文件放进了子文件夹、游戏目录的 mods）。", 13, white, true), 8);
        var files = Directory.Exists(dir) ? Directory.GetFiles(dir, "*", SearchOption.AllDirectories) : new string[0];
        var names = files.Select(x=>Path.GetFileName(x)).Select(n=>n.EndsWith(OffSuffix,StringComparison.OrdinalIgnoreCase)? n.Substring(0,n.Length-OffSuffix.Length):n).Where(IsPlugin).Distinct(StringComparer.OrdinalIgnoreCase).OrderBy(n=>n).ToList();
        if(names.Count==0) Add(body,T("未发现插件。请将可信的 ASI 或 DLL 放在 MOD 文件夹根目录。",13,muted));
        foreach(string name in names){
            string path=Path.Combine(dir,name), off=path+OffSuffix;
            bool on=File.Exists(path), clash=on && File.Exists(off);
            bool hook=name.Equals("ViceHook.dll",StringComparison.OrdinalIgnoreCase), menu=name.Equals("BogdyMenu.asi",StringComparison.OrdinalIgnoreCase);
            string title=menu?"Bogdy Menu  ·  游戏修改器":hook?"ViceHook  ·  插件加载器":Path.GetFileNameWithoutExtension(name);
            string hint=clash?"有同名停用副本，请先在文件夹中核对。":name+(hook?"  ·  部分 ASI 插件依赖此组件。":menu?"  ·  保留修改器配置和汉化。":"");
            ModRow(title,hint,on,master && !clash,()=>{
                Idle();
                if(hook && on && Directory.GetFiles(dir,"*.asi").Length>0) throw new Exception("请先关闭 ASI 插件，或用总开关暂停所有 MOD。");
                if(!on && name.EndsWith(".asi",StringComparison.OrdinalIgnoreCase) && File.Exists(Path.Combine(dir,"ViceHook.dll"+OffSuffix))) throw new Exception("请先开启 ViceHook 插件加载器。");
                File.Move(on?path:off,on?off:path); Render();
            });
        }
        var row=Row(); Add(row,Btn("打开 MOD 文件夹",()=>{Directory.CreateDirectory(dir);Open(dir);},165)); Add(row,Btn("刷新列表",()=>Render(),110)); Add(row,Btn("返回画面设置",()=>Go(1),140)); Add(body,row,18);
        Add(body,T("单独停用只更改插件文件后缀，不删除文件。F9、F10 是内置菜单，不受影响。",13,muted),14);
    }
    void GraphicsPage()
    {
        Profiles();
        Section("手柄 · DualSense 原生震动强度");
        string[] hv = { "off", "-6", "6", "14", "20" };
        string[] hl = { "关", "低（−6 dB）", "中（+6 dB）", "高（+14 dB）", "强（+20 dB）" };
        string hcur = Pref("haptics", "20");
        int hi = Array.IndexOf(hv, hcur); if (hi < 0) hi = 4;
        var hRow = Row();
        Add(hRow, Btn(hl[hi], delegate
        {
            int next = (Array.IndexOf(hv, Pref("haptics", "20")) + 1) % hv.Length;
            if (next < 0) next = 0;
            string v = hv[next];
            WriteAtomic(ConfigFile, Put(File.Exists(ConfigFile) ? File.ReadAllText(ConfigFile) : "", "studio.haptics", v));
            legacy["studio.haptics"] = v;
            Render();
        }, 170, true));
        Add(hRow, T("点击切换：关 / 低 / 中 / 高 / 强（下次启动生效）", 12, muted));
        Add(body, hRow, 0);
        Section("预热 / 编译并行线程数");
        string[] jv = { "auto", "4", "8", "12", "16", "24" };
        string[] jl = { "自动", "4 线程", "8 线程", "12 线程", "16 线程", "24 线程" };
        int ji = Array.IndexOf(jv, Pref("prepare_jobs", "auto")); if (ji < 0) ji = 0;
        var jRow = Row();
        Add(jRow, Btn(jl[ji], delegate
        {
            int next = (Array.IndexOf(jv, Pref("prepare_jobs", "auto")) + 1) % jv.Length;
            if (next < 0) next = 0;
            string v = jv[next];
            WriteAtomic(ConfigFile, Put(File.Exists(ConfigFile) ? File.ReadAllText(ConfigFile) : "", "studio.prepare_jobs", v));
            legacy["studio.prepare_jobs"] = v;
            Render();
        }, 170, true));
        Add(jRow, T("只影响「预热着色器」的并行度（直接点切换）；机器核多/内存大可调高", 12, muted));
        Add(body, jRow, 0);
        Add(body,Btn("MOD 管理   ·   修改器与插件    →",()=>Go(4),260,false,36),6);
        var grid = new UniformGrid { Columns = 3, Margin = new Thickness(0, 0, -10, 0) };
        foreach (string key in keys)
        {
            string k = key;
            var cell = new StackPanel { Margin = new Thickness(0, 0, 10, 13) };
            Add(cell, T(captions[k][0], 13, muted));
            var pick = Btn(LabelOf(k) + ((k == "resolution" && _selectedId != "custom") ? "   · 固定" : "   ▾"),
                           delegate {}, 0, false, 42);
            pick.IsEnabled = child == null && !(k == "resolution" && _selectedId != "custom");
            pick.Margin = new Thickness(0, 6, 0, 0);
            pick.Click += delegate
            {
                var menu = new ContextMenu { PlacementTarget = pick, Placement = PlacementMode.Bottom,
                                             MinWidth = pick.ActualWidth, FontSize = 14 };
                for (int i = 0; i < choices[k].Length; i++)
                {
                    string v = choices[k][i];
                    var mi = new MenuItem { Header = captions[k][i + 1], IsChecked = Val(k) == v };
                    mi.Click += delegate
                    {
                        Guard(() =>
                              {
                                  if (k == "frame_generation" && v != "off" && Val("upscaler") == "off")
                                      throw new Exception("请先开启超分辨率。");
                                  if (k == "frame_generation") {
                                      string flag = v == "xessplus" ? "1" : (v == "fsrproxy" || v == "xess3" || v == "xess4" ? v : "0");
                                      string keyName = "studio.xefg." + _selectedId;
                                      Commit(Change(original, k, v.StartsWith("xess") ? "xess" : (v.StartsWith("fsr") ? "fsr" : v)));
                                      WriteAtomic(ConfigFile, Put(File.Exists(ConfigFile) ? File.ReadAllText(ConfigFile) : "", keyName, flag));
                                      legacy[keyName] = flag;
                                      Render();
                                  } else Commit(Change(original, k, v));
                              });
                    };
                    menu.Items.Add(mi);
                }
                menu.IsOpen = true;
            };
            Add(cell, pick);
            Add(grid, cell);
        }
        Add(body, grid);
        Add(body, Box(T("每档独立保存 F10 修改，共用存档。全局光照极高使用全分辨率反射，可能增加显存与 GPU 耗时。", 13,
                        muted)));
        var r = Row();
        Add(r, Btn("重置本档", () =>
                               {
                                   if (Confirm("恢复本档画面默认值？"))
                                       Commit(Seed(original, false));
                               }));
        Add(r, Btn("导入旧版设置",
                   () =>
                   {
                       var src = Path.Combine(Path.GetDirectoryName(SettingsFile()), "settings.ini");
                       if (!File.Exists(src))
                           throw new Exception("未找到旧版设置。");
                       if (Confirm("用旧版设置覆盖本档？"))
                       {
                           var t = File.ReadAllText(src);
                           Commit(_selectedId == "custom" ? t : Put(t, "resolution", CurrentProfile().Resolution));
                       }
                   }));
        Add(r, Btn("打开配置目录", () => Open(Path.GetDirectoryName(SettingsFile()))));
        Add(body, r);
        var snaps = Row();
        string dir = Path.Combine(DataDir, "NightFix-Profiles", _selectedId);
        Add(snaps, Btn("保存画质快照",
                       () =>
                       {
                           Idle();
                           WriteAtomic(Path.Combine(dir, DateTime.Now.ToString("yyyyMMdd-HHmmss-fff") + ".ini"),
                                       original);
                           notice = "画质快照已保存";
                           Tick();
                       }));
        Add(snaps,
            Btn("还原画质快照",
                () =>
                {
                    Idle();
                    if (!Directory.Exists(dir))
                        throw new Exception("本档尚无快照。");
                    var pick = new Microsoft.Win32.OpenFileDialog { InitialDirectory = dir, Filter = "本档快照|*.ini" };
                    if (pick.ShowDialog() != true)
                        return;
                    if (!string.Equals(Path.GetDirectoryName(pick.FileName), dir, StringComparison.OrdinalIgnoreCase))
                        throw new Exception("请选择本档目录内的快照。");
                    string text = File.ReadAllText(pick.FileName);
                    if (!text.Contains("[picture]") ||
                        Get(text, "upscaler_mode") == "default" && !text.Contains("upscaler_mode"))
                        throw new Exception("快照格式错误。");
                    if (Confirm("恢复所选画质配置？当前配置会自动备份。"))
                    {
                        WriteAtomic(
                            Path.Combine(dir, "before-" + DateTime.Now.ToString("yyyyMMdd-HHmmss-fff") + ".ini"),
                            original);
                        Commit(text);
                    }
                }));
        Add(body, snaps, 9);
    }
    class Sample
    {
        public string file, tune = "历史";
        public List<double> frames = new List<double>();
        public double avg;
        public int guards;
        public List<double> gaps = new List<double>(), gpu = new List<double>();
        public double pendingGap, pendingGpu;
        public string Summary()
        {
            return File.GetLastWriteTime(file).ToString("MM/dd HH:mm") + "    ·    " + avg.ToString("F1") +
                   " 基础 FPS    ·    " + frames.Count + " 个区间  ·  " + tune;
        }
    }
    List<Sample> history;
    List<Sample> History()
    {
        if (history != null)
            return history;
        history = new List<Sample>();
        if (!Directory.Exists(LogsDir))
            return history;
        foreach (var f in Directory.GetFiles(LogsDir, "gui-*.log")
                     .Where(x => !Path.GetFileName(x).Contains("prepare"))
                     .OrderByDescending(x => File.GetLastWriteTime(x))
                     .Take(20))
        {
            try
            {
                var a = new Sample { file = f };
                foreach (var line in File.ReadLines(f))
                {
                    if (line.StartsWith("NightFix Studio:") || line.StartsWith("Theseus Studio:"))
                    {
                        a.tune = line.Contains("timing=True") ? "GPU 计时" : "标准";
                    }
                    if (line.Contains("VRAM guard #"))
                        a.guards++;
                    if (line.Contains("time by what ran"))
                    {
                        var times = Regex.Match(line, @"graphics queue ([0-9.]+) ms.*?between lists ([0-9.]+) ");
                        if (times.Success)
                        {
                            a.pendingGpu = double.Parse(times.Groups[1].Value, CultureInfo.InvariantCulture);
                            a.pendingGap = double.Parse(times.Groups[2].Value, CultureInfo.InvariantCulture);
                        }
                        continue;
                    }
                    if (!line.Contains(" draws/frame"))
                        continue;
                    var m = Regex.Match(line, @"([0-9.]+) fps, .*?, (\d+) draws/frame");
                    if (m.Success && int.Parse(m.Groups[2].Value) >= 5000)
                    {
                        a.frames.Add(double.Parse(m.Groups[1].Value, CultureInfo.InvariantCulture));
                        if (a.pendingGpu > 0)
                        {
                            a.gpu.Add(a.pendingGpu);
                            a.gaps.Add(a.pendingGap);
                        }
                    }
                    a.pendingGpu = 0;
                }
                if (a.frames.Count > 0)
                {
                    a.avg = a.frames.Average();
                    history.Add(a);
                }
            }
            catch (IOException)
            {
            }
            catch (FormatException)
            {
            }
        }
        return history;
    }
    Sample Latest()
    {
        return History().FirstOrDefault();
    }
    void Section(string title)
    {
        Add(body, T(title, 16, white, true), 8);
        Add(body, new Border { Height = 10 });
    }
    void Report()
    {
        var a = Latest();
        if (a != null)
        {
            var wrap = new StackPanel();
            Add(wrap, T(a.Summary(), 17, white, true));
            var chart = new Canvas { Width = 760, Height = 128 };
            double max = Math.Max(40, a.frames.Max() + 3);
            var line = new Polyline { Stroke = B(accent), StrokeThickness = 2.5 };
            for (int i = 0; i < a.frames.Count; i++)
                line.Points.Add(new Point(i * 754.0 / Math.Max(1, a.frames.Count - 1), 125 - 120 * a.frames[i] / max));
            double y = 125 - 120 * 32 / max;
            chart.Children.Add(new Line { X1 = 0, X2 = 758, Y1 = y, Y2 = y, Stroke = B("#BFBFBF"),
                                          StrokeDashArray = new DoubleCollection { 4, 5 } });
            chart.Children.Add(line);
            Add(wrap, new Viewbox { Child = chart, Stretch = Stretch.Uniform, Height = 126 });
            Add(wrap, T("橙线 32 FPS  ·  仅统计每帧 ≥ 5000 次绘制的日志区间，约每 5 秒一条，不含插帧。", 12, muted));
            Add(wrap,
                T("显存保护触发 " + a.guards + " 次    ·    " +
                      (a.gpu.Count == 0 ? "本次未记录分项计时"
                                        : "图形队列 " + a.gpu.Average().ToString("F1") + " ms    ·    列表间隔 " +
                                              a.gaps.Average().ToString("F1") + " ms（已包含）"),
                  13, accent),
                8);
            Add(body, Box(wrap));
        }
        if (a != null)
        {
            Section("本局帧率分布");
            var stats = new UniformGrid { Columns = 3 };
            foreach (var pair in new[] { new[] { "最低区间", a.frames.Min().ToString("F1") + " FPS" },
                                         new[] { "最高区间", a.frames.Max().ToString("F1") + " FPS" },
                                         new[] { "达到 32 帧的区间",
                                                 a.frames.Count(v => v >= 32) + " / " + a.frames.Count } })
            {
                var c = new StackPanel();
                Add(c, T(pair[0], 12, muted));
                Add(c, T(pair[1], 18, white, true), 6);
                var tile = Box(c);
                tile.Margin = new Thickness(0, 0, 8, 4);
                Add(stats, tile);
            }
            Add(body, stats);
        }
        var buttons = Row();
        Add(buttons, Btn("刷新报告", () =>
                                     {
                                         history = null;
                                         Render();
                                     }));
        Add(buttons, Btn("打开日志文件夹", () => Open(LogsDir)));
        Add(body, buttons, 10);
        Add(body,
            Btn((timing ? "已勾选" : "未勾选") + "    下次启动记录 GPU 分项耗时",
                () =>
                {
                    Idle();
                    timing = !timing;
                    Render();
                },
                275, timing),
            12);
        Section("最近记录   ·   点击打开日志");
        foreach (var h in History().Take(6))
        {
            var captured = h;
            Add(body, Btn(Path.GetFileName(h.file) + "     /     " + h.Summary(), () => Open(captured.file)), 5);
        }
        if (a == null)
            Add(body, T("暂无大世界采样。", 14, muted));
    }
    static string KbName(string k)
    {
        switch (k)
        {
            case "Sensitivity": return "灵敏度";
            case "NativeAim": return "原生瞄准";
            case "AimSensitivity": return "瞄准灵敏度";
            case "InvertY": return "反转 Y 轴";
            case "MenuMouse": return "菜单鼠标";
            case "Prompts": return "按键提示";
            case "AutoPadLayout": return "自动手柄布局";
            case "KeyboardDriving": return "键盘驾驶";
            case "VehicleAutoCenter": return "载具镜头回正";
            case "NativeActions": return "原生动作";
            case "WheelWeaponSwitch": return "滚轮切武器";
            case "Headlights": return "车灯";
            case "QuickThrow": return "快速投掷";
            case "SwitchShoulder": return "切换肩位";
            case "Dive": return "潜水";
            case "VehicleAim": return "载具瞄准";
            case "Horn": return "喇叭";
            case "Handbrake": return "手刹";
            case "AircraftYawLeft": return "飞机左偏航";
            case "AircraftYawRight": return "飞机右偏航";
            case "AircraftPitchForward": return "飞机俯冲";
            case "AircraftPitchBack": return "飞机拉升";
            case "AircraftGear": return "起落架";
            case "Focus": return "自由视角";
            case "RightStickMouse": return "右摇杆鼠标";
            case "MoveUp": return "前进";
            case "MoveDown": return "后退";
            case "MoveLeft": return "左移";
            case "MoveRight": return "右移";
            case "Sprint": return "冲刺";
            case "SprintMode": return "冲刺方式";
            case "RT": return "右扳机";
            case "LT": return "左扳机";
            case "A": return "A 键";
            case "B": return "B 键";
            case "X": return "X 键";
            case "Y": return "Y 键";
            case "LB": return "左肩键";
            case "RB": return "右肩键";
            case "LS": return "左摇杆";
            case "RS": return "右摇杆";
            case "Menu": return "菜单";
            case "View": return "视图";
            case "DpadUp": return "十字键上";
            case "DpadDown": return "十字键下";
            case "DpadLeft": return "十字键左";
            case "DpadRight": return "十字键右";
            case "LookUp": return "视角上";
            case "LookDown": return "视角下";
            case "LookLeft": return "视角左";
            case "LookRight": return "视角右";
            default: return k;
        }
    }
    string BindingsFile()
    {
        foreach (var p in new[] { Path.Combine(AppDir, "bindings.ini"), Path.Combine(GetGameFolder(), "bindings.ini") })
            if (File.Exists(p))
                return p;
        return Path.Combine(AppDir, "bindings.ini");
    }
    readonly Dictionary<string, TextBox> _kb = new Dictionary<string, TextBox>();
    readonly Dictionary<string, string> _kbVal = new Dictionary<string, string>();
    string _kbCapture;
    Button _kbCaptureBtn;
    static bool KbBoolKey(string k)
    {
        return k == "NativeAim" || k == "InvertY" || k == "MenuMouse" || k == "KeyboardDriving" || k == "NativeActions" || k == "WheelWeaponSwitch" || k == "AutoPadLayout";
    }
    Button KbButton(string text, Action click)
    {
        var b = new Button { Content = text, Width = 110, Height = 30, FontSize = 13,
                             Background = B("#1E1E1E"), Foreground = B(white), Cursor = System.Windows.Input.Cursors.Hand };
        b.Click += delegate { Guard(click); };
        return b;
    }
    UIElement KeyWidget(string k, string v)
    {
        if (KbBoolKey(k))
        {
            bool on = v == "1" || v.Equals("on", StringComparison.OrdinalIgnoreCase) || v.Equals("true", StringComparison.OrdinalIgnoreCase);
            Button b = null;
            Action sync = () => { b.Content = on ? "开" : "关"; b.Background = B(on ? white : "#1E1E1E"); b.Foreground = B(on ? bg : white); _kbVal[k] = on ? "1" : "0"; };
            b = KbButton("", () => { on = !on; sync(); });
            sync();
            return b;
        }
        if (k == "VehicleAutoCenter")
        {
            string[] opts = { "auto", "off", "on" };
            int idx = Math.Max(0, Array.IndexOf(opts, v.ToLowerInvariant()));
            Button b = null;
            Action sync = () => { b.Content = idx == 0 ? "自动" : idx == 1 ? "关" : "开"; _kbVal[k] = opts[idx]; };
            b = KbButton("", () => { idx = (idx + 1) % 3; sync(); });
            sync();
            return b;
        }
        if (k == "SprintMode")
        {
            string[] opts = { "tap", "hold" };
            int idx = v.ToLowerInvariant() == "hold" ? 1 : 0;
            Button b = null;
            Action sync = () => { b.Content = idx == 0 ? "轻按" : "长按"; _kbVal[k] = opts[idx]; };
            b = KbButton("", () => { idx = 1 - idx; sync(); });
            sync();
            return b;
        }
        if (k == "Prompts")
        {
            string[] opts = { "auto", "xbox", "playstation", "kbm" };
            int idx = Math.Max(0, Array.IndexOf(opts, v.ToLowerInvariant()));
            Button b = null;
            Action sync = () => { b.Content = idx == 0 ? "自动" : idx == 1 ? "手柄" : idx == 2 ? "PS 手柄" : "键鼠"; _kbVal[k] = opts[idx]; };
            b = KbButton("", () => { idx = (idx + 1) % 4; sync(); });
            sync();
            return b;
        }
        if (k == "Sensitivity" || k == "AimSensitivity")
        {
            var tb = new TextBox { Text = v, Width = 110, Height = 30,
                                   Background = B("#111111"), Foreground = B(white), BorderBrush = B("#3A3A3A"),
                                   CaretBrush = B(white), FontFamily = new FontFamily("Consolas"), FontSize = 13,
                                   VerticalContentAlignment = VerticalAlignment.Center, Padding = new Thickness(6, 0, 6, 0) };
            tb.TextChanged += delegate { _kbVal[k] = tb.Text.Trim(); };
            return tb;
        }
        var kb = KbButton(string.IsNullOrEmpty(v) ? "未设置" : v, () => { });
        kb.Width = 170;
        kb.Click += delegate
        {
            _kbCapture = k;
            _kbCaptureBtn = kb;
            kb.Content = "按任意键…（Esc 取消）";
        };
        return kb;
    }
    static string KbToken(System.Windows.Input.Key key)
    {
        var k = key == System.Windows.Input.Key.System ? System.Windows.Input.Key.None : key;
        if (k >= System.Windows.Input.Key.A && k <= System.Windows.Input.Key.Z) return k.ToString();
        if (k >= System.Windows.Input.Key.D0 && k <= System.Windows.Input.Key.D9) return ((int)(k - System.Windows.Input.Key.D0)).ToString();
        if (k >= System.Windows.Input.Key.F1 && k <= System.Windows.Input.Key.F12) return k.ToString();
        switch (k)
        {
            case System.Windows.Input.Key.Space: return "Space";
            case System.Windows.Input.Key.LeftShift: case System.Windows.Input.Key.RightShift: return "Shift";
            case System.Windows.Input.Key.LeftCtrl: case System.Windows.Input.Key.RightCtrl: return "Ctrl";
            case System.Windows.Input.Key.LeftAlt: case System.Windows.Input.Key.RightAlt: return "Alt";
            case System.Windows.Input.Key.Tab: return "Tab";
            case System.Windows.Input.Key.Back: return "Backspace";
            case System.Windows.Input.Key.Enter: return "Enter";
            case System.Windows.Input.Key.Delete: return "Delete";
            case System.Windows.Input.Key.Insert: return "Insert";
            case System.Windows.Input.Key.Home: return "Home";
            case System.Windows.Input.Key.End: return "End";
            case System.Windows.Input.Key.PageUp: return "PageUp";
            case System.Windows.Input.Key.PageDown: return "PageDown";
            case System.Windows.Input.Key.Up: return "Up";
            case System.Windows.Input.Key.Down: return "Down";
            case System.Windows.Input.Key.Left: return "Left";
            case System.Windows.Input.Key.Right: return "Right";
            case System.Windows.Input.Key.CapsLock: return "CapsLock";
            case System.Windows.Input.Key.OemSemicolon: return "Semicolon";
            case System.Windows.Input.Key.OemPlus: return "Equals";
            case System.Windows.Input.Key.OemComma: return "Comma";
            case System.Windows.Input.Key.OemMinus: return "Minus";
            case System.Windows.Input.Key.OemPeriod: return "Period";
            case System.Windows.Input.Key.OemQuestion: return "Slash";
            case System.Windows.Input.Key.OemTilde: return "Grave";
            case System.Windows.Input.Key.OemOpenBrackets: return "LBracket";
            case System.Windows.Input.Key.OemCloseBrackets: return "RBracket";
            case System.Windows.Input.Key.OemPipe: return "Backslash";
            case System.Windows.Input.Key.OemQuotes: return "Quote";
            default: return null;
        }
    }
    void KeybindsPage()
    {
        _kbVal.Clear(); _kbCapture = null; _kbCaptureBtn = null;
        string file = BindingsFile();
        if (!File.Exists(file))
        {
            Add(body, T("未找到 bindings.ini：启动一次游戏后会自动生成，也可放在游戏目录或启动器目录。", 14, muted));
            return;
        }
        Section("鼠标 / 键盘键位（开关项直接点切换，按键项点一下后按新键）");
        foreach (var raw in File.ReadAllLines(file))
        {
            string line = raw.Trim();
            if (line.Length == 0 || line.StartsWith("#") || !line.Contains("="))
                continue;
            int eq = line.IndexOf('=');
            string k = line.Substring(0, eq).Trim(), v = line.Substring(eq + 1).Trim();
            _kbVal[k] = v;
            var w = KeyWidget(k, v);
            var row = new DockPanel();
            DockPanel.SetDock(w, Dock.Right);
            row.Children.Add(w);
            row.Children.Add(T(KbName(k), 14, white, true));
            Add(body, Box(row, card, 10));
        }
        var bar = Row();
        Add(bar, Btn("保存键位", SaveKeybinds, 130, true));
        Add(bar, Btn("打开 bindings.ini", () => Process.Start("notepad.exe", "\"" + file + "\""), 170));
        Add(body, bar, 6);
    }
    void SaveKeybinds()
    {
        if (_kbCapture != null)
            return;
        string file = BindingsFile();
        if (!File.Exists(file))
            return;
        string text = File.ReadAllText(file);
        foreach (var kv in _kbVal)
        {
            var r = new Regex(@"(?im)^([ \t]*" + Regex.Escape(kv.Key) + @"[ \t]*=[ \t]*)[^;#\r\n]*");
            if (r.IsMatch(text))
                text = r.Replace(text, m => m.Groups[1].Value + kv.Value);
        }
        WriteAtomic(file, text);
        notice = "键位已保存（F10 → Controls 里也能看到）";
        Tick();
    }    void RuntimesPage()
    {
        Section("运行环境自检");
        string game = GetGameFolder();
        string eng = ExePath;
        string sdl = File.Exists(Path.Combine(AppDir, "SDL3.dll")) || File.Exists(Path.Combine(game, "SDL3.dll")) ? "OK" : "缺少（DualSense 会退回 XInput）";
        var rows = new List<string[]> {
            new[] { "游戏目录", ValidGameFolder(game) ? "OK" : "未找到 game_scarlett_master.exe", game },
            new[] { "主程序", File.Exists(eng) ? "OK" : "缺少", eng },
            new[] { "FSR", File.Exists(Path.Combine(AppDir, "fsr", "amd_fidelityfx_loader_dx12.dll")) ? "OK" : "缺少", Path.Combine(AppDir, "fsr") },
            new[] { "XeSS", File.Exists(Path.Combine(AppDir, "xess", "libxess.dll")) ? "OK" : "缺少", Path.Combine(AppDir, "xess") },
            new[] { "XeSS 多帧组件", File.Exists(Path.Combine(AppDir, "XeSS-Multi", "Theseus-Engine.exe")) ? "OK" : "缺少", Path.Combine(AppDir, "XeSS-Multi") },
            new[] { "SDL3（DualSense 必需）", sdl, Path.Combine(AppDir, "SDL3.dll") },
            new[] { "键位配置", File.Exists(Path.Combine(AppDir, "bindings.ini")) ? "OK" : "未生成", Path.Combine(AppDir, "bindings.ini") },
            new[] { "着色器替换包", Directory.Exists(Path.Combine(AppDir, "shader-night-studio")) ? Directory.GetFiles(Path.Combine(AppDir, "shader-night-studio"), "*.dxil").Length + " 个 DXIL" : "缺少", Path.Combine(AppDir, "shader-night-studio") },
            new[] { "存档", Directory.Exists(GetSaveFolder()) ? "OK" : "暂无", GetSaveFolder() },
            new[] { "缓存", Directory.Exists(CacheDir) ? "OK" : "尚未生成", CacheDir }
        };
        foreach (var r in rows)
        {
            var row = new DockPanel();
            var st = T(r[1], 13, white, true);
            st.Width = 280;
            st.TextWrapping = TextWrapping.Wrap;
            st.TextAlignment = TextAlignment.Right;
            DockPanel.SetDock(st, Dock.Right);
            row.Children.Add(st);
            var c = new StackPanel();
            Add(c, T(r[0], 14, white, true));
            Add(c, T(r[2], 12, muted), 2);
            Add(row, c);
            Add(body, Box(row, card, 11));
        }
        try
        {
            string root = Path.GetPathRoot(AppDir);
            var d = new DriveInfo(root);
            Section("磁盘");
            Add(body, T(root + "    可用 " + (d.AvailableFreeSpace / 1073741824.0).ToString("F1") + " GB   /   共 " + (d.TotalSize / 1073741824.0).ToString("F1") + " GB", 14, white, true));
        }
        catch { }
        var bar = Row();
        Add(bar, Btn("重新检查", () => Render(), 120, true));
        Add(bar, Btn("打开启动器目录", () => Open(AppDir), 150));
        Add(body, bar, 8);
    }    void Open(string path)
    {
        if (!File.Exists(path) && !Directory.Exists(path))
            throw new Exception("路径还不存在：" + path);
        if(Directory.Exists(path)) Process.Start("explorer.exe", "\""+path+"\""); else if(Path.GetExtension(path).Equals(".log",StringComparison.OrdinalIgnoreCase)) Process.Start("notepad.exe", "\""+path+"\""); else throw new Exception("只支持打开文件夹和运行日志。");
    }
    void ChooseGame()
    {
        Idle();
        using (var d = new Forms.FolderBrowserDialog { Description = "选择直接包含 game_scarlett_master.exe 的文件夹",
                                                       ShowNewFolderButton = false })
        {
            if (d.ShowDialog() != Forms.DialogResult.OK)
                return;
            if (!ValidGameFolder(d.SelectedPath))
                throw new Exception("未找到游戏主程序。");
            WriteAtomic(GameFile, d.SelectedPath);
            notice = "游戏目录已保存";
            Render();
        }
    }
    void FilesPage()
    {
        var r = Row();
        Add(r, Btn("更改游戏目录", ChooseGame));
        Add(r, Btn("更改缓存位置", MoveCache, 130, true));
        Add(r, Btn("备份存档", Backup, 125, true));
        Add(r, Btn("打开备份", () => Open(Path.Combine(DataDir, "NightFix-Backups"))));
        Add(body, r);
        Section("本机文件");
        foreach (var item in new[] { new[] { "游戏", GetGameFolder() }, new[] { "存档", GetSaveFolder() },
                                     new[] { "画面配置", Path.GetDirectoryName(SettingsFile()) },
                                     new[] { "缓存", CacheDir }, new[] { "日志", LogsDir },
                                     new[] { "启动器", AppDir } })
        {
            string dir = item[1];
            var row = new DockPanel();
            var b = Btn("打开", () => Open(dir), 82);
            DockPanel.SetDock(b, Dock.Right);
            Add(row, b);
            var c = new StackPanel();
            Add(c, T(item[0], 14, white, true));
            Add(c, T(dir == "" ? "尚未设置" : dir, 12, muted), 2);
            Add(row, c);
            Add(body, Box(row, card, 11));
        }
    }
    void MoveCache()
    {
        Idle();
        using (var d = new Forms.FolderBrowserDialog { Description = "选择新的缓存位置（会移动当前缓存，游戏需先退出）", ShowNewFolderButton = true })
        {
            if (d.ShowDialog() != Forms.DialogResult.OK)
                return;
            string target = Path.Combine(d.SelectedPath, "Theseus-cache");
            try
            {
                if (string.Equals(Path.GetFullPath(target).TrimEnd('\\'), Path.GetFullPath(CacheDir).TrimEnd('\\'), StringComparison.OrdinalIgnoreCase))
                    return;
                notice = "正在移动缓存…";
                Tick();
                if (Directory.Exists(CacheDir))
                {
                    CopyDir(CacheDir, target);
                    Directory.Delete(CacheDir, true);
                }
                else
                {
                    Directory.CreateDirectory(target);
                }
                CacheDir = target;
                string t = File.Exists(ConfigFile) ? File.ReadAllText(ConfigFile) : "";
                WriteAtomic(ConfigFile, Put(t, "cache.dir", target));
                notice = "缓存位置已更改：" + target;
            }
            catch (Exception ex)
            {
                notice = "移动失败：" + ex.Message;
            }
            Render();
        }
    }
    static void CopyDir(string src, string dst)
    {
        Directory.CreateDirectory(dst);
        foreach (var f in Directory.GetFiles(src))
            File.Copy(f, Path.Combine(dst, Path.GetFileName(f)), true);
        foreach (var s in Directory.GetDirectories(src))
            CopyDir(s, Path.Combine(dst, Path.GetFileName(s)));
    }    void Backup()
    {
        Idle();
        var src = GetSaveFolder();
        if (!Directory.Exists(src) || Directory.GetFiles(src, "*", SearchOption.AllDirectories).Length == 0)
            throw new Exception("未找到存档。");
        var dir = Path.Combine(DataDir, "NightFix-Backups");
        Directory.CreateDirectory(dir);
        string file = Path.Combine(dir, DateTime.Now.ToString("yyyyMMdd-HHmmss-fff") + ".zip");
        ZipFile.CreateFromDirectory(src, file + ".part");
        using (var z = ZipFile.OpenRead(file + ".part"))
        {
            if (z.Entries.Count == 0)
                throw new Exception("备份为空");
        }
        File.Move(file + ".part", file);
        notice = "已备份：" + Path.GetFileName(file);
        Tick();
    }
    void Personal()
    {
        Section("主题色");
        var r = new UniformGrid { Columns = 4 };
        foreach (var p in new[] { "#FFFFFF|薄荷海岸", "#FFB783|落日橙", "#B8A2FF|紫罗兰", "#89C8FF|晴空蓝" })
        {
            var pair = p.Split('|');
            var b = Btn((accent == pair[0] ? "✓  " : "") + pair[1],
                        () =>
                        {
                            accent = pair[0];
                            SavePrefs();
                            Render();
                        },
                        0, true, 56);
            b.Background = B(pair[0]);
            Add(r, b);
        }
        Add(body, r);
        Section("首页封面");
        var buttons = Row();
        Add(buttons, Btn("选择本地图片",
                         () =>
                         {
                             var pick = new Microsoft.Win32.OpenFileDialog { Filter = "图片|*.png;*.jpg;*.jpeg;*.bmp" };
                             if (pick.ShowDialog() == true)
                             {
                                 using (var stream = File.OpenRead(pick.FileName))
                                     BitmapFrame.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
                                 wall = pick.FileName;
                                 SavePrefs();
                                 Go(0);
                             }
                         }));
        Add(buttons, Btn("恢复日落夜景", () =>
                                         {
                                             wall = "";
                                             SavePrefs();
                                             Go(0);
                                         }));
        Add(body, buttons);
        Add(body, T(wall == "" ? "当前使用内置夜景" : wall, 13, muted), 12);
        Section("窗口行为");
        Add(body, Btn((mini ? "已开启" : "已关闭") + "    启动游戏后自动最小化",
                      () =>
                      {
                          mini = !mini;
                          SavePrefs();
                          Render();
                      },
                      280, mini));
        Add(body, T("预热时保持窗口可见。运行中可从任务栏打开启动器，点击「退出游戏」正常关闭。", 13, muted), 12);
    }
    bool Confirm(string s)
    {
        return MessageBox.Show(this, s, "Theseus", MessageBoxButton.YesNo, MessageBoxImage.Question) ==
               MessageBoxResult.Yes;
    }
    void ExitGame()
    {
        var p = child;
        if (p == null || action != "run" || p.HasExited)
            return;
        if (!Confirm("确定退出当前游戏？请先完成存档。"))
            return;
        CloseOwned(p);
    }
    void CloseOwned(Process p)
    {
        if (p != child || action != "run" || p.HasExited)
            return;
        p.Refresh();
        if (p.MainWindowHandle == IntPtr.Zero || !p.CloseMainWindow())
            throw new Exception("游戏窗口尚未就绪，请稍后重试。没有强制结束进程。");
        progress = "正在等待游戏正常退出…";
        Tick();
    }
    void CancelPrepare()
    {
        var p = child;
        if (p == null || action != "prepare")
            return;
        try { if (!p.HasExited) p.Kill(); } catch { }
        progress = "已取消预热";
    }
    void Start(string mode)
    {
        Idle();
        if (!ValidGameFolder(GetGameFolder()))
        {
            ChooseGame();
            return;
        }
        if (!File.Exists(ExePath))
            throw new Exception("未找到 Theseus 主程序。");
        if (LoadProfile() != original)
        {
            original = LoadProfile();
            Render();
            throw new Exception("已读入外部修改，请确认画面设置后再启动。");
        }
        if (Val("upscaler") == "off" && Val("frame_generation") != "off" && Val("frame_generation") != "default")
            throw new Exception("请先开启超分辨率或关闭帧生成。");
        if (!File.Exists(SettingsFile()))
            WriteAtomic(SettingsFile(), original);
        Directory.CreateDirectory(LogsDir);
        var start = BuildStartInfo(mode);
        if (mode == "run" && start.WorkingDirectory != AppDir) {
            string mult = start.EnvironmentVariables["BOGDY_XESS_FG"];
            var ini = Path.Combine(start.WorkingDirectory,"OptiScaler.ini");
            string wanted = File.ReadAllText(Path.Combine(start.WorkingDirectory, "Theseus-"+mult+"x.ini"));
            if (!File.Exists(ini) || File.ReadAllText(ini) != wanted) WriteAtomic(ini,wanted);
        }
        Run(start, mode);
    }
    void Run(ProcessStartInfo psi, string mode)
    {
        string stem = Path.Combine(LogsDir, "gui-" + (mode == "prepare" ? "prepare-" : "") + _selectedId + "-" +
                                                DateTime.Now.ToString("yyyyMMdd-HHmmss-fff"));
        lastLog = stem + ".log";
        var p = new Process { StartInfo = psi };
        var log = new StreamWriter(lastLog, false, new UTF8Encoding(false));
        var output = new StreamWriter(stem + ".stdout.txt", false, new UTF8Encoding(false));
        log.AutoFlush = output.AutoFlush = true;
        p.OutputDataReceived += (s, e) =>
        {
            if (e.Data == null)
                return;
            try
            {
                output.WriteLine(e.Data);
            }
            catch (IOException)
            {
            }
            if (mode == "prepare" && e.Data.StartsWith("PROGRESS "))
                progress = e.Data.Substring(9);
        };
        p.ErrorDataReceived += (s, e) =>
        {
            if (e.Data != null)
                try
                {
                    log.WriteLine(e.Data);
                    if (mode == "run" && e.Data.Contains(" draws/frame")) {
                        var m=Regex.Match(e.Data,@"([0-9.]+) fps, .*?, (\d+) draws/frame");
                        int draws;
                        if(m.Success && int.TryParse(m.Groups[2].Value,out draws))
                            progress=draws>=5000 ? m.Groups[1].Value+" 基础 FPS  ·  "+draws+" 次绘制" : "低负载区间，未计入平均帧";
                    }
                }
                catch (IOException)
                {
                }
        };
        try
        {
            if (!p.Start())
                throw new Exception("启动失败");
        }
        catch
        {
            log.Dispose();
            output.Dispose();
            p.Dispose();
            throw;
        }
        try
        {
            log.WriteLine("Theseus Studio: profile=" + _selectedId + " timing=" + timing);
        }
        catch (IOException)
        {
        }
        child = p;
        action = mode;
        progress = "";
        began = DateTime.Now;
        if (mode == "run")
            timing = false;
        p.BeginErrorReadLine();
        p.BeginOutputReadLine();
        System.Threading.Tasks.Task.Run(delegate {
            p.WaitForExit();
            int code = p.ExitCode;
            log.Dispose();
            output.Dispose();
            Dispatcher.BeginInvoke(new Action(delegate {
                if (child != p)
                    return;
                child = null;
                action = "";
                p.Dispose();
                pulse.Stop();
                history = null;
                notice =
                    (mode == "prepare" ? "预热" : "游戏") +
                    (code == 0 ? (mode == "prepare" ? "完成" : "已退出") : "异常结束，退出码 " + code + "，请查看日志");
                if (WindowState == WindowState.Minimized)
                    WindowState = WindowState.Normal;
                Guard(() =>
                      {
                          original = LoadProfile();
                          Render();
                      });
            }));
        });
        pulse.Start();
        Render();
        if (mode == "run" && mini)
            WindowState = WindowState.Minimized;
    }
    void Screenshot(string dest)
    {
        var el = (FrameworkElement)Content;
        el.Measure(new Size(1064, 704));
        el.Arrange(new Rect(0, 0, 1064, 704));
        el.UpdateLayout();
        var bmp = new RenderTargetBitmap(1064, 704, 96, 96, PixelFormats.Pbgra32);
        bmp.Render(el);
        var png = new PngBitmapEncoder();
        png.Frames.Add(BitmapFrame.Create(bmp));
        using (var stream = File.Create(dest)) png.Save(stream);
    }
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    static extern bool ShowWindowAsync(IntPtr h, int n);
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    static extern bool SetForegroundWindow(IntPtr h);
    [STAThread]
    public static int Main(string[] args)
    {
        Func<string, string> arg = k =>
            args.Where(x => x.StartsWith("--" + k + "=")).Select(x => x.Substring(k.Length + 3)).FirstOrDefault();
        bool check = args.Contains("--verify") || arg("dump-plan") != null || arg("screenshot") != null;
        try
        {
            using (var mutex = new System.Threading.Mutex(false, "Local\\VictoryNightFixUI2"))
            {
                if (!check)
                    try
                    {
                        if (!mutex.WaitOne(0))
                        {
                            foreach (var p in Process.GetProcessesByName(Process.GetCurrentProcess().ProcessName))
                            {
                                if (p.Id != Process.GetCurrentProcess().Id && p.MainWindowHandle != IntPtr.Zero)
                                {
                                    ShowWindowAsync(p.MainWindowHandle, 9);
                                    SetForegroundWindow(p.MainWindowHandle);
                                    break;
                                }
                            }
                            return 0;
                        }
                    }
                    catch (System.Threading.AbandonedMutexException)
                    {
                    }
                RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
                var app = new Application();
                var w = new StudioWindow(arg("profile"));
                int n;
                if (int.TryParse(arg("page"), out n) && n >= 0 && n < w.pages.Length)
                    w.Go(n);
                if (arg("screenshot") != null)
                    w.Screenshot(arg("screenshot"));
                if (arg("dump-plan") != null)
                    w.DumpPlan(arg("dump-plan"));
                if (args.Contains("--verify"))
                    return w.VerifyPaths(arg("verify-log")) ? 0 : 1;
                if (check)
                    return 0;
                app.DispatcherUnhandledException += (s, e) =>
                {
                    MessageBox.Show(e.Exception.Message, "Theseus");
                    e.Handled = true;
                };
                return app.Run(w);
            }
        }
        catch (Exception e)
        {
            try
            {
                File.WriteAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "studio-error.log"),
                                  e.ToString());
            }
            catch
            {
            }
            if (!check)
                MessageBox.Show(e.Message, "启动失败");
            return 1;
        }
    }
}
}
