# Reusable studio preview generator for PrismDeck
# Captures real v1.3.0-beta.5+ footage against a vibrant refraction backdrop:
#   - docs/preview-demo.gif   (~9s infinite loop, Median-Cut 256-color + LZW, < 10 MB)
#   - docs/preview-bottom.png (horizontal Aurora dock)
#   - docs/preview-menu.png   (unclipped beta.5 liquid-glass right-click menu)
#   - docs/preview-side.png   (auto-morphed Left vertical column, Violet theme)
# Preserves release\games.json byte-for-byte via backup/restore.

param(
    [string]$ExePath = "f:\BitLab\game-island\release\PrismDeck.exe",
    [string]$GamesJson = "f:\BitLab\game-island\release\games.json",
    [string]$LogoPath = "f:\BitLab\game-island\assets\prismdeck-logo.png",
    [string]$OutDir = "f:\BitLab\game-island\docs"
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path $ExePath)) { throw "Missing EXE: $ExePath" }
if (-not (Test-Path $GamesJson)) { throw "Missing games.json: $GamesJson" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$backupPath = Join-Path $env:TEMP "prismdeck_preview_games_backup.json"
Copy-Item $GamesJson $backupPath -Force
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

Get-Process PrismDeck -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 350

try {
    Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

public static class PdPreviewStudio {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, int dwData, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();

    public static void LeftClick(int x, int y) {
        SetCursorPos(x, y); Application.DoEvents(); Thread.Sleep(45);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(40);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }
    public static void RightClick(int x, int y) {
        SetCursorPos(x, y); Application.DoEvents(); Thread.Sleep(55);
        mouse_event(0x0008, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(45);
        mouse_event(0x0010, 0, 0, 0, UIntPtr.Zero);
    }

    static GraphicsPath RoundedRect(RectangleF r, float rad) {
        var p = new GraphicsPath();
        float d = rad * 2f;
        p.AddArc(r.X, r.Y, d, d, 180, 90);
        p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        p.CloseFigure();
        return p;
    }

    public static Form CreateBackdrop(string logoPath) {
        var f = new Form();
        f.FormBorderStyle = FormBorderStyle.None;
        f.StartPosition = FormStartPosition.Manual;
        f.Bounds = new Rectangle(0, 0, 1920, 1080);
        f.ShowInTaskbar = false;
        f.BackColor = Color.FromArgb(6, 9, 18);

        var bmp = new Bitmap(1920, 1080, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp)) {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;

            using (var bg = new LinearGradientBrush(new Rectangle(0, 0, 1920, 1080),
                Color.FromArgb(7, 10, 24), Color.FromArgb(18, 10, 32), 32f)) {
                g.FillRectangle(bg, 0, 0, 1920, 1080);
            }

            Action<float, float, float, float, Color, int> orb = (cx, cy, rx, ry, col, a) => {
                using (var path = new GraphicsPath()) {
                    path.AddEllipse(cx - rx, cy - ry, rx * 2, ry * 2);
                    using (var pgb = new PathGradientBrush(path)) {
                        pgb.CenterColor = Color.FromArgb(a, col);
                        pgb.SurroundColors = new Color[] { Color.FromArgb(0, col) };
                        g.FillPath(pgb, path);
                    }
                }
            };
            // Rich colorful bokeh + aurora behind bottom & left edge for unmistakable SDF refraction
            orb(630, 885, 450, 290, Color.FromArgb(6, 182, 212), 230);
            orb(985, 915, 430, 270, Color.FromArgb(124, 58, 237), 215);
            orb(1295, 870, 430, 285, Color.FromArgb(244, 63, 94), 210);
            orb(860, 560, 540, 320, Color.FromArgb(56, 189, 248), 95);
            orb(1210, 530, 410, 270, Color.FromArgb(168, 85, 247), 95);
            orb(620, 1010, 300, 160, Color.FromArgb(245, 158, 11), 140);
            orb(90, 460, 260, 360, Color.FromArgb(139, 92, 246), 195);
            orb(110, 740, 240, 260, Color.FromArgb(6, 182, 212), 185);

            // Crisp diagonal refraction proof lines
            for (int i = -6; i < 16; i++) {
                using (var pen = new Pen(Color.FromArgb(i % 3 == 0 ? 44 : 16, 210, 230, 255), i % 3 == 0 ? 2.1f : 1f)) {
                    int x0 = i * 112 + 150;
                    g.DrawLine(pen, x0, 1080, x0 + 480, 280);
                }
            }

            // Rounded colorful refraction ribbons directly behind the bottom pill
            Action<float, float, float, float, Color, int> softPill = (x, y, w, h, col, a) => {
                using (var p = RoundedRect(new RectangleF(x, y, w, h), w * 0.45f))
                using (var br = new LinearGradientBrush(new RectangleF(x, y, w, h),
                    Color.FromArgb(a, col), Color.FromArgb(a / 3, col), 90f)) {
                    g.FillPath(br, p);
                }
            };
            softPill(626, 868, 56, 160, Color.FromArgb(56, 189, 248), 128);
            softPill(872, 880, 48, 150, Color.FromArgb(250, 204, 21), 112);
            softPill(1096, 862, 58, 170, Color.FromArgb(244, 114, 182), 122);
            softPill(1214, 882, 46, 144, Color.FromArgb(52, 211, 153), 108);

            // Subtle ribbon behind left vertical dock too
            softPill(18, 390, 112, 46, Color.FromArgb(56, 189, 248), 120);
            softPill(18, 520, 112, 46, Color.FromArgb(244, 114, 182), 115);
            softPill(18, 650, 112, 46, Color.FromArgb(250, 204, 21), 105);

            // Vignette
            using (var path = new GraphicsPath()) {
                path.AddEllipse(240, 140, 1440, 1140);
                using (var pgb = new PathGradientBrush(path)) {
                    pgb.CenterColor = Color.FromArgb(0, 4, 6, 14);
                    pgb.SurroundColors = new Color[] { Color.FromArgb(180, 4, 6, 14) };
                    g.FillRectangle(pgb, 0, 0, 1920, 1080);
                }
            }

            // New evolved diamond brand badge top-left inside bottom-crop frame
            if (File.Exists(logoPath)) {
                using (var logo = Image.FromFile(logoPath)) {
                    g.DrawImage(logo, 594, 482, 30, 30);
                }
            }
            using (var tf = new Font("Segoe UI", 13.5f, FontStyle.Bold))
            using (var sf = new Font("Segoe UI", 9.5f, FontStyle.Regular))
            using (var wb = new SolidBrush(Color.FromArgb(225, 244, 248, 255)))
            using (var mb = new SolidBrush(Color.FromArgb(155, 195, 215, 245))) {
                g.DrawString("PRISMDECK  v1.3.0-beta.5", tf, wb, 632, 482);
                g.DrawString("Rust  ·  GLSL 330 Liquid Glass  ·  ~0% Idle GPU  ·  Offline", sf, mb, 633, 504);
            }
        }
        f.BackgroundImage = bmp;
        f.Show();
        f.TopMost = true; f.BringToFront(); f.Activate();
        Application.DoEvents();
        Thread.Sleep(200);
        f.TopMost = false;
        Application.DoEvents();
        return f;
    }

    public static Bitmap CaptureRaw(int cx, int cy, int cw, int ch, int curX, int curY, bool showRing, bool clicking, string caption) {
        var b = new Bitmap(cw, ch, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(b)) {
            g.CopyFromScreen(cx, cy, 0, 0, new Size(cw, ch), CopyPixelOperation.SourceCopy);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;

            if (!string.IsNullOrEmpty(caption)) {
                using (var f = new Font("Segoe UI", 11.5f, FontStyle.Bold)) {
                    var sz = g.MeasureString(caption, f);
                    float px = cw - sz.Width - 26f;
                    float py = 14f;
                    using (var pr = RoundedRect(new RectangleF(px - 10f, py - 3f, sz.Width + 20f, sz.Height + 6f), 11f)) {
                        using (var br = new SolidBrush(Color.FromArgb(175, 14, 20, 38))) g.FillPath(br, pr);
                        using (var pen = new Pen(Color.FromArgb(135, 56, 189, 248), 1.3f)) g.DrawPath(pen, pr);
                    }
                    using (var tb = new SolidBrush(Color.FromArgb(245, 242, 248, 255)))
                        g.DrawString(caption, f, tb, px, py);
                }
            }

            if (showRing) {
                int lx = curX - cx; int ly = curY - cy;
                if (lx >= 0 && ly >= 0 && lx < cw && ly < ch) {
                    float r = clicking ? 8f : 11f;
                    using (var fill = new SolidBrush(Color.FromArgb(clicking ? 145 : 40, 255, 255, 255)))
                        g.FillEllipse(fill, lx - r, ly - r, r * 2, r * 2);
                    using (var pen = new Pen(Color.FromArgb(clicking ? 255 : 210, 240, 248, 255), clicking ? 2.4f : 1.6f))
                        g.DrawEllipse(pen, lx - r, ly - r, r * 2, r * 2);
                }
            }
        }
        return b;
    }

    public static Point FindFrostDot(Bitmap frame, int cropX, int cropY) {
        int sumX = 0, sumY = 0, cnt = 0;
        for (int ly = 120; ly < 320; ly++) {
            int run = 0, sx = 0;
            for (int lx = 260; lx < frame.Width - 15; lx++) {
                Color c = frame.GetPixel(lx, ly);
                if (c.R > 210 && c.G > 215 && c.B > 230) {
                    if (run == 0) sx = lx;
                    run++;
                } else {
                    if (run >= 10 && run <= 22) {
                        sumX += sx + run / 2; sumY += ly; cnt++;
                    }
                    run = 0;
                }
            }
        }
        if (cnt == 0) return Point.Empty;
        return new Point(cropX + sumX / cnt, cropY + sumY / cnt);
    }

    struct Pix { public byte R, G, B; }
    struct Box { public int Start, End; }

    static byte[] BuildMedianCutPalette(List<Bitmap> frames, int step) {
        var samples = new List<Pix>(220000);
        int strideFrames = Math.Max(1, frames.Count / 28);
        for (int fi = 0; fi < frames.Count; fi += strideFrames) {
            var bmp = frames[fi];
            var bd = bmp.LockBits(new Rectangle(0, 0, bmp.Width, bmp.Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            try {
                int stride = bd.Stride; byte[] row = new byte[stride];
                for (int y = 0; y < bmp.Height; y += step) {
                    Marshal.Copy(bd.Scan0 + y * stride, row, 0, stride);
                    for (int x = 0; x < bmp.Width; x += step) {
                        int o = x * 4;
                        samples.Add(new Pix { B = row[o], G = row[o + 1], R = row[o + 2] });
                    }
                }
            } finally { bmp.UnlockBits(bd); }
        }
        var arr = samples.ToArray();
        var boxes = new List<Box> { new Box { Start = 0, End = arr.Length } };
        while (boxes.Count < 256) {
            int splitIdx = -1, bestRange = -1, bestChan = 0;
            for (int i = 0; i < boxes.Count; i++) {
                var bx = boxes[i]; if (bx.End - bx.Start < 2) continue;
                int rMin=255,rMax=0,gMin=255,gMax=0,bMin=255,bMax=0;
                for (int k = bx.Start; k < bx.End; k++) {
                    var p = arr[k];
                    if (p.R < rMin) rMin = p.R; if (p.R > rMax) rMax = p.R;
                    if (p.G < gMin) gMin = p.G; if (p.G > gMax) gMax = p.G;
                    if (p.B < bMin) bMin = p.B; if (p.B > bMax) bMax = p.B;
                }
                int rr = rMax - rMin, gr = gMax - gMin, br = bMax - bMin;
                int mx = Math.Max(rr, Math.Max(gr, br));
                if (mx > bestRange) { bestRange = mx; splitIdx = i; bestChan = (mx == rr) ? 0 : (mx == gr ? 1 : 2); }
            }
            if (splitIdx < 0 || bestRange == 0) break;
            var t = boxes[splitIdx];
            Array.Sort(arr, t.Start, t.End - t.Start, Comparer<Pix>.Create((a, b) =>
                bestChan == 0 ? a.R.CompareTo(b.R) : bestChan == 1 ? a.G.CompareTo(b.G) : a.B.CompareTo(b.B)));
            int mid = (t.Start + t.End) / 2;
            boxes[splitIdx] = new Box { Start = t.Start, End = mid };
            boxes.Add(new Box { Start = mid, End = t.End });
        }
        byte[] pal = new byte[256 * 3];
        for (int i = 0; i < boxes.Count && i < 256; i++) {
            var bx = boxes[i]; long sr = 0, sg = 0, sb = 0; int cnt = Math.Max(1, bx.End - bx.Start);
            for (int k = bx.Start; k < bx.End; k++) { sr += arr[k].R; sg += arr[k].G; sb += arr[k].B; }
            pal[i * 3] = (byte)(sr / cnt); pal[i * 3 + 1] = (byte)(sg / cnt); pal[i * 3 + 2] = (byte)(sb / cnt);
        }
        return pal;
    }

    static byte[] BuildRgbLut(byte[] pal) {
        byte[] lut = new byte[32768];
        for (int r5 = 0; r5 < 32; r5++) {
            int r = (r5 << 3) | (r5 >> 2);
            for (int g5 = 0; g5 < 32; g5++) {
                int g = (g5 << 3) | (g5 >> 2);
                for (int b5 = 0; b5 < 32; b5++) {
                    int b = (b5 << 3) | (b5 >> 2);
                    int best = 0, bestD = int.MaxValue;
                    for (int i = 0; i < 256; i++) {
                        int dr = r - pal[i * 3], dg = g - pal[i * 3 + 1], db = b - pal[i * 3 + 2];
                        int d = dr * dr * 3 + dg * dg * 4 + db * db * 2;
                        if (d < bestD) { bestD = d; best = i; if (d == 0) break; }
                    }
                    lut[(r5 << 10) | (g5 << 5) | b5] = (byte)best;
                }
            }
        }
        return lut;
    }

    static readonly int[,] Bayer4 = new int[4,4] {
        { -8,  0, -6,  2 }, {  4, -4,  6, -2 }, { -5,  3, -7,  1 }, {  7, -1,  5, -3 }
    };

    static byte[] QuantizeFrame(Bitmap bmp, byte[] lut) {
        int w = bmp.Width, h = bmp.Height; byte[] idx = new byte[w * h];
        var bd = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        try {
            int stride = bd.Stride; byte[] row = new byte[stride];
            for (int y = 0; y < h; y++) {
                Marshal.Copy(bd.Scan0 + y * stride, row, 0, stride);
                int by = y & 3, ro = y * w;
                for (int x = 0; x < w; x++) {
                    int o = x * 4, d = Bayer4[by, x & 3] >> 1;
                    int r = row[o + 2] + d; if (r < 0) r = 0; else if (r > 255) r = 255;
                    int g = row[o + 1] + d; if (g < 0) g = 0; else if (g > 255) g = 255;
                    int b = row[o]     + d; if (b < 0) b = 0; else if (b > 255) b = 255;
                    idx[ro + x] = lut[((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)];
                }
            }
        } finally { bmp.UnlockBits(bd); }
        return idx;
    }

    static void WriteLzw(Stream s, byte[] pixels) {
        s.WriteByte(8);
        var block = new byte[255]; int blockLen = 0, bitBuf = 0, bitCount = 0, codeSize = 9, nextCode = 258, maxCode = 511;
        var dict = new Dictionary<int, int>(4096);
        Action flush = () => { if (blockLen > 0) { s.WriteByte((byte)blockLen); s.Write(block, 0, blockLen); blockLen = 0; } };
        Action<int> emit = (code) => {
            bitBuf |= (code << bitCount); bitCount += codeSize;
            while (bitCount >= 8) { block[blockLen++] = (byte)(bitBuf & 0xFF); bitBuf >>= 8; bitCount -= 8; if (blockLen == 255) flush(); }
        };
        emit(256); int prefix = pixels[0];
        for (int i = 1; i < pixels.Length; i++) {
            int k = pixels[i], key = (prefix << 8) | k, found;
            if (dict.TryGetValue(key, out found)) prefix = found;
            else {
                emit(prefix);
                if (nextCode < 4096) {
                    dict[key] = nextCode++;
                    if (nextCode > maxCode + 1 && codeSize < 12) { codeSize++; maxCode = (1 << codeSize) - 1; }
                } else { emit(256); dict.Clear(); codeSize = 9; nextCode = 258; maxCode = 511; }
                prefix = k;
            }
        }
        emit(prefix); emit(257);
        if (bitCount > 0) { block[blockLen++] = (byte)(bitBuf & 0xFF); if (blockLen == 255) flush(); }
        flush(); s.WriteByte(0);
    }

    public static void SaveCleanGif(List<Bitmap> frames, int delayCs, string outPath) {
        int w = frames[0].Width, h = frames[0].Height;
        byte[] pal = BuildMedianCutPalette(frames, 2);
        byte[] lut = BuildRgbLut(pal);
        using (var fs = new FileStream(outPath, FileMode.Create, FileAccess.Write)) {
            fs.Write(new byte[] { (byte)'G',(byte)'I',(byte)'F',(byte)'8',(byte)'9',(byte)'a' }, 0, 6);
            fs.WriteByte((byte)(w & 0xFF)); fs.WriteByte((byte)(w >> 8));
            fs.WriteByte((byte)(h & 0xFF)); fs.WriteByte((byte)(h >> 8));
            fs.WriteByte(0xF7); fs.WriteByte(0); fs.WriteByte(0);
            fs.Write(pal, 0, 768);
            fs.Write(new byte[] { 0x21,0xFF,0x0B,(byte)'N',(byte)'E',(byte)'T',(byte)'S',(byte)'C',(byte)'A',(byte)'P',(byte)'E',(byte)'2',(byte)'.',(byte)'0',0x03,0x01,0x00,0x00,0x00 }, 0, 19);
            for (int i = 0; i < frames.Count; i++) {
                var idx = QuantizeFrame(frames[i], lut);
                int d = (i == frames.Count - 1) ? delayCs + 8 : delayCs;
                fs.Write(new byte[] { 0x21,0xF9,0x04,0x04,(byte)(d & 0xFF),(byte)(d >> 8),0x00,0x00 }, 0, 8);
                fs.WriteByte(0x2C); fs.WriteByte(0); fs.WriteByte(0); fs.WriteByte(0); fs.WriteByte(0);
                fs.WriteByte((byte)(w & 0xFF)); fs.WriteByte((byte)(w >> 8));
                fs.WriteByte((byte)(h & 0xFF)); fs.WriteByte((byte)(h >> 8));
                fs.WriteByte(0);
                WriteLzw(fs, idx);
            }
            fs.WriteByte(0x3B);
        }
    }
}
"@

    [PdPreviewStudio]::SetProcessDPIAware() | Out-Null
    $backdrop = [PdPreviewStudio]::CreateBackdrop($LogoPath)

    # 1. BOTTOM DOCK + DEMO GIF + MENU PNG
    $cfg = Get-Content $backupPath -Raw | ConvertFrom-Json
    $cfg.dock_edge = "Bottom"
    $cfg.bottom_anchor = @{ center_x = 960; bottom_y = 1005 }
    $cfg.glass_theme = "Aurora"
    $cfg.glass_tint = 0.34
    $cfg.glass_frost = 0.86
    $cfg.show_in_streams = $true
    $cfg | Add-Member -NotePropertyName language -NotePropertyValue "En" -Force
    [System.IO.File]::WriteAllText($GamesJson, ($cfg | ConvertTo-Json -Depth 10), $utf8NoBom)

    $proc = Start-Process -FilePath $ExePath -PassThru
    Start-Sleep -Milliseconds 2200
    if ($proc.HasExited) { throw "PrismDeck exited early" }

    # Re-pin backdrop directly behind topmost PrismDeck
    $backdrop.TopMost = $true; [System.Windows.Forms.Application]::DoEvents()
    $backdrop.TopMost = $false; [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 200

    # Save crisp static preview-bottom.png
    [PdPreviewStudio]::SetCursorPos(700, 680) | Out-Null
    Start-Sleep -Milliseconds 200
    $botPng = [PdPreviewStudio]::CaptureRaw(590, 815, 740, 200, 0, 0, $false, $false, "")
    $botPng.Save((Join-Path $OutDir "preview-bottom.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $botPng.Dispose()

    # Choreographed 9s studio GIF (760x555 -> 684x500)
    $cw = 760; $ch = 555; $cropX = 580; $cropY = 460
    $pillY = 941; $nextChevX = 1237; $prevChevX = 683; $divX = 1134
    $rawFrames = New-Object System.Collections.Generic.List[System.Drawing.Bitmap]
    function Grab([int]$x, [int]$y, [bool]$ring, [bool]$clk, [string]$cap) {
        $rawFrames.Add([PdPreviewStudio]::CaptureRaw($cropX, $cropY, $cw, $ch, $x, $y, $ring, $clk, $cap))
    }
    function Glide([int]$x0, [int]$y0, [int]$x1, [int]$y1, [int]$steps, [int]$ms, [string]$cap) {
        for ($s = 1; $s -le $steps; $s++) {
            $t = $s / [double]$steps; $e = $t * $t * (3.0 - 2.0 * $t)
            $x = [int][Math]::Round($x0 + ($x1 - $x0) * $e)
            $y = [int][Math]::Round($y0 + ($y1 - $y0) * $e)
            [PdPreviewStudio]::SetCursorPos($x, $y) | Out-Null
            [System.Windows.Forms.Application]::DoEvents()
            Start-Sleep -Milliseconds $ms
            Grab $x $y $true $false $cap
        }
    }

    for ($i = 0; $i -lt 4; $i++) { Start-Sleep -Milliseconds 42; Grab 700 680 $false $false "HOVER & AURA" }
    Glide 700 680 760 $pillY 5 32 "HOVER & AURA"
    Glide 760 $pillY 975 $pillY 9 36 "HOVER & AURA"
    for ($i = 0; $i -lt 3; $i++) { Start-Sleep -Milliseconds 40; Grab 975 $pillY $true $false "HOVER & AURA" }
    Glide 975 $pillY 1100 $pillY 5 34 "HOVER & AURA"

    Glide 1100 $pillY $nextChevX $pillY 4 32 "CAPPED-PILL SCROLL"
    [PdPreviewStudio]::LeftClick($nextChevX, $pillY)
    Grab $nextChevX $pillY $true $true "CAPPED-PILL SCROLL"
    for ($i = 0; $i -lt 6; $i++) { Start-Sleep -Milliseconds 38; Grab $nextChevX $pillY $true $false "CAPPED-PILL SCROLL" }
    [PdPreviewStudio]::LeftClick($nextChevX, $pillY)
    Grab $nextChevX $pillY $true $true "CAPPED-PILL SCROLL"
    for ($i = 0; $i -lt 6; $i++) { Start-Sleep -Milliseconds 38; Grab $nextChevX $pillY $true $false "CAPPED-PILL SCROLL" }

    # Return to start divider cleanly & open full unclipped beta.5 menu
    [PdPreviewStudio]::LeftClick($prevChevX, $pillY); Start-Sleep -Milliseconds 250
    [PdPreviewStudio]::LeftClick($prevChevX, $pillY); Start-Sleep -Milliseconds 260
    [PdPreviewStudio]::RightClick($divX, $pillY)
    Grab $divX $pillY $true $true "LIVE GLASS THEMES"
    for ($i = 0; $i -lt 6; $i++) { Start-Sleep -Milliseconds 44; Grab $divX $pillY $false $false "LIVE GLASS THEMES" }

    # Save crisp static preview-menu.png straight from the live unclipped beta.5 menu!
    $menuPng = [PdPreviewStudio]::CaptureRaw($cropX, $cropY, $cw, $ch, 0, 0, $false, $false, "")
    $menuPng.Save((Join-Path $OutDir "preview-menu.png"), [System.Drawing.Imaging.ImageFormat]::Png)

    $frost = [PdPreviewStudio]::FindFrostDot($menuPng, $cropX, $cropY)
    $menuPng.Dispose()
    $fx = if ($frost.IsEmpty) { 1218 } else { $frost.X }
    $fy = if ($frost.IsEmpty) { 640 } else { $frost.Y }
    Write-Host "Detected Frost dot at ($fx, $fy)"

    $lx = $divX; $ly = $pillY; $prevCap = "LIVE GLASS THEMES"
    foreach ($step in @(
        @{ name = "ROSE THEME";   dx = -80;  dy = 0 },
        @{ name = "MINT THEME";   dx = -53;  dy = 0 },
        @{ name = "CYAN THEME";   dx = -132; dy = 0 },
        @{ name = "AURORA THEME"; dx = -159; dy = 0 }
    )) {
        $tx = $fx + $step.dx; $ty = $fy + $step.dy
        Glide $lx $ly $tx $ty 4 28 $prevCap
        [PdPreviewStudio]::LeftClick($tx, $ty)
        Start-Sleep -Milliseconds 90
        Grab $tx $ty $true $true $step.name
        for ($h = 0; $h -lt 7; $h++) { Start-Sleep -Milliseconds 42; Grab $tx $ty $false $false $step.name }
        $lx = $tx; $ly = $ty; $prevCap = $step.name
    }
    [PdPreviewStudio]::LeftClick(660, 660)
    for ($h = 0; $h -lt 6; $h++) { Start-Sleep -Milliseconds 44; Grab 660 660 $false $false "PRISMDECK BETA.5" }

    $proc | Stop-Process -Force; Start-Sleep -Milliseconds 250

    # Downscale to 684x500 & encode clean Median-Cut GIF (< 10 MB, ~9.5s loop)
    $encFrames = New-Object System.Collections.Generic.List[System.Drawing.Bitmap]
    foreach ($rf in $rawFrames) {
        $sb = New-Object System.Drawing.Bitmap(684, 500, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $gg = [System.Drawing.Graphics]::FromImage($sb)
        $gg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $gg.DrawImage($rf, 0, 0, 684, 500); $gg.Dispose()
        $encFrames.Add($sb); $rf.Dispose()
    }
    $gifPath = Join-Path $OutDir "preview-demo.gif"
    [PdPreviewStudio]::SaveCleanGif($encFrames, 9, $gifPath)
    foreach ($b in $encFrames) { $b.Dispose() }
    Write-Host "GIF saved: $gifPath ($((Get-Item $gifPath).Length) bytes, $($rawFrames.Count) frames)"

    # 2. LEFT VERTICAL COLUMN (Violet theme) -> docs/preview-side.png
    $cfg.dock_edge = "Left"
    $cfg.bottom_anchor = @{ center_x = 14; bottom_y = 540 }
    $cfg.glass_theme = "Violet"
    $cfg.glass_tint = 0.42
    $cfg.glass_frost = 0.86
    [System.IO.File]::WriteAllText($GamesJson, ($cfg | ConvertTo-Json -Depth 10), $utf8NoBom)
    $proc = Start-Process -FilePath $ExePath -PassThru
    Start-Sleep -Milliseconds 2000
    [PdPreviewStudio]::RightClick(114, 540)
    Start-Sleep -Milliseconds 480
    $sidePng = [PdPreviewStudio]::CaptureRaw(0, 240, 440, 600, 0, 0, $false, $false, "")
    $sidePng.Save((Join-Path $OutDir "preview-side.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $sidePng.Dispose()
    $proc | Stop-Process -Force; Start-Sleep -Milliseconds 200

    $backdrop.Close(); $backdrop.Dispose()
    Write-Host "ALL 4 PREVIEW ASSETS GENERATED CLEANLY"
}
finally {
    Get-Process PrismDeck -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 250
    Copy-Item $backupPath $GamesJson -Force
    Remove-Item $backupPath -Force -ErrorAction SilentlyContinue
    Start-Process -FilePath $ExePath
}
