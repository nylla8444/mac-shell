# Draws our own wallpaper: layered dunes at dusk (dark) or in the morning (light). Not an Apple picture.
param([string]$Out, [int]$W = 1920, [int]$H = 1200, [switch]$Light)
Add-Type -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.GdiPlus, System.Private.Windows.Core -TypeDefinition @"
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class Dunes {
  static double[] Mix(double[] a, double[] b, double t) { t = Math.Max(0, Math.Min(1, t)); t = t*t*(3-2*t); return new[]{a[0]+(b[0]-a[0])*t, a[1]+(b[1]-a[1])*t, a[2]+(b[2]-a[2])*t}; }
  static double[] C(int h) { return new double[]{(h>>16)&255,(h>>8)&255,h&255}; }
  public static void Draw(string path, int w, int h, bool light) {
    int[] sky = light ? new[]{0x8FC4F2,0xCFE3F7,0xFCE6CF} : new[]{0x14163A,0x5A2F78,0xF2785C};
    int[] top = light ? new[]{0xF7D9BC,0xF3BFA3,0xE79C8E,0xB97F9E,0x7A6BA6} : new[]{0xE8606A,0xB2417A,0x76307F,0x43256F,0x1F1849};
    int[] low = light ? new[]{0xF4C6A6,0xE8A590,0xC98397,0x8F70A3,0x5A5590} : new[]{0xA23A74,0x6C2C78,0x40236B,0x221A4E,0x0D0D2A};
    var buf = new byte[w*h*4];
    for (int y = 0; y < h; y++) {
      var rnd = new Random(y*7919+13);
      for (int x = 0; x < w; x++) {
        double u = (double)x/w, v = (double)y/h;
        var c = v < .32 ? Mix(C(sky[0]),C(sky[1]),v/.32) : Mix(C(sky[1]),C(sky[2]),(v-.32)/.26);
        double sx = u-.70, sy = (v-.40)*h/w, d = Math.Sqrt(sx*sx+sy*sy);
        c = Mix(c, light ? new double[]{255,250,238} : new double[]{255,206,150}, Math.Exp(-d*d*26)*.75);
        for (int i = 0; i < 5; i++) {
          double p = i*1.7+.6;
          double edge = .47+i*.105 + .055*Math.Sin(u*(3.1+i*.35)+p) + .028*Math.Sin(u*(6.3-i*.5)+p*2.3) - .05*(u-.5)*(i%2==0?1:-1);
          double t = (v-edge)*h; if (t < -1) continue;
          double depth = (v-edge)/(.16+.03*i);
          double slope = Math.Cos(u*(3.1+i*.35)+p);
          var g = Mix(C(top[i]), C(low[i]), depth + .18*slope);
          double rim = Math.Exp(-Math.Max(0,t)/(9+4*i))*(light?.30:.34)*(.55+.45*slope);
          g = Mix(g, new double[]{255,226,200}, Math.Max(0,rim));
          double a = Math.Max(0, Math.Min(1, t+1));
          for (int k = 0; k < 3; k++) c[k] += (g[k]-c[k])*a;
        }
        int o = (y*w+x)*4; double n = rnd.NextDouble()*2-1;
        for (int k = 0; k < 3; k++) buf[o+2-k] = (byte)Math.Max(0, Math.Min(255, c[k]+n+.5));
        buf[o+3] = 255;
      }
    }
    using (var b = new Bitmap(w, h, PixelFormat.Format32bppArgb)) {
      var l = b.LockBits(new Rectangle(0,0,w,h), ImageLockMode.WriteOnly, b.PixelFormat); Marshal.Copy(buf, 0, l.Scan0, buf.Length); b.UnlockBits(l); b.Save(path, ImageFormat.Png);
    }
  }
}
"@
[Dunes]::Draw($Out, $W, $H, $Light.IsPresent)
Get-Item $Out | ForEach-Object { "$($_.Name) $([math]::Round($_.Length/1MB,2)) MB" }
