// Sonde jetable, mêmes octets et cadence que bench_probe.rs.
using System;
using System.Diagnostics;
using System.Threading;
[assembly: System.Reflection.AssemblyFileVersion("1.0.0.0")]

internal static class Probe {
    static volatile int state;
    static long Sum(byte[] pixels) {
        long result = 0;
        for (int i = 0; i < pixels.Length; ++i) result += pixels[i];
        return result;
    }
    static void Listen() {
        for (;;) {
            string line = Console.ReadLine();
            if (line == "play") state = 1;
            else if (line == "pause") state = 0;
            else { state = 2; break; }
        }
    }
    static void Main() {
        byte[] pixels = new byte[4096 * 4096];
        for (int i = 0; i < pixels.Length; ++i) pixels[i] = (byte)i;
        Console.WriteLine("READY " + Sum(pixels));
        Thread listener = new Thread(Listen);
        listener.IsBackground = true;
        listener.Start();
        int frames = 0;
        Stopwatch timer = Stopwatch.StartNew();
        for (int tick = 1; tick <= 800; tick++) {
            if (state == 2) break;
            if (state == 1) {
                for (int pass = 0; pass < 4; ++pass)
                    if (Sum(pixels) != 2139095040L) throw new Exception("Somme incorrecte");
                ++frames;
            }
            Thread.Sleep(Math.Max(0, tick * 125 - (int)timer.ElapsedMilliseconds));
        }
        Console.WriteLine(frames);
    }
}
