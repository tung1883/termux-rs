package com.termux.terminal;

import java.io.FileInputStream;
import java.lang.reflect.Proxy;
import java.util.Arrays;

/** Emulator-only baseline: feeds a trace to Termux's real TerminalEmulator.append().
 *  usage: Bench <trace> [chunkKiB=64] [runs=10] [cols=80] [rows=24] [transcript=2000] */
public class Bench {
    public static void main(String[] a) throws Exception {
        byte[] data;
        try (FileInputStream in = new FileInputStream(a[0])) { data = in.readAllBytes(); }
        int chunk = (a.length > 1 ? Integer.parseInt(a[1]) : 64) * 1024;
        int runs = a.length > 2 ? Integer.parseInt(a[2]) : 10;
        int cols = a.length > 3 ? Integer.parseInt(a[3]) : 80;
        int rows = a.length > 4 ? Integer.parseInt(a[4]) : 24;
        int transcript = a.length > 5 ? Integer.parseInt(a[5]) : 2000;
        TerminalOutput out = new TerminalOutput() {
            public void write(byte[] d, int o, int c) {}
            public void titleChanged(String o, String n) {}
            public void onCopyTextToClipboard(String t) {}
            public void onPasteTextFromClipboard() {}
            public void onBell() {}
            public void onColorsChanged() {}
        };
        TerminalSessionClient client = (TerminalSessionClient) Proxy.newProxyInstance(
            Bench.class.getClassLoader(), new Class<?>[]{TerminalSessionClient.class},
            (p, m, args) -> {
                Class<?> r = m.getReturnType();
                if (r == boolean.class) return false;
                if (r == int.class) return 0;
                return null;
            });
        double[] mbps = new double[runs];
        Runtime rt = Runtime.getRuntime();
        long gc0 = 0;
        for (int i = 0; i < runs + 1; i++) {
            TerminalEmulator e = new TerminalEmulator(out, cols, rows, 10, 20, transcript, client);
            byte[] buf = new byte[chunk];
            long t = System.nanoTime();
            for (int off = 0; off < data.length; off += chunk) {
                int n = Math.min(chunk, data.length - off);
                System.arraycopy(data, off, buf, 0, n);
                e.append(buf, n);
            }
            double s = (System.nanoTime() - t) / 1e9;
            if (i > 0) mbps[i - 1] = data.length / 1e6 / s;
        }
        Arrays.sort(mbps);
        System.out.printf("bytes=%d chunk=%dKiB runs=%d median=%.1f MB/s p5=%.1f min=%.1f max=%.1f usedHeapMB=%d%n",
            data.length, chunk / 1024, runs, mbps[runs / 2], mbps[runs / 20], mbps[0], mbps[runs - 1],
            (rt.totalMemory() - rt.freeMemory()) >> 20);
    }
}
