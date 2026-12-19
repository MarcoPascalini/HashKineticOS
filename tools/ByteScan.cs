using System;
using System.IO;

// Count bytes by low bit group and print a rotating XOR fingerprint.
static class ByteScan {
    static int Weight(int value) {
        switch (value & 7) {
            case 0: return 3;
            case 1: return 7;
            case 2: return 11;
            case 3: return 13;
            case 4: return 17;
            case 5: return 19;
            case 6: return 23;
            default: return 29;
        }
    }
    static int Main(string[] args) {
        if (args.Length != 2) return 2;
        byte[] bytes = File.ReadAllBytes(Path.Combine(args[0], args[1]));
        uint fingerprint = 0;
        int score = 0;
        for (int i = 0; i < bytes.Length; i++) {
            fingerprint = ((fingerprint << 5) | (fingerprint >> 27)) ^ bytes[i];
            score += Weight(bytes[i]) * (i % 31);
        }
        Console.WriteLine(bytes.Length);
        Console.WriteLine(score);
        long packed = ((long)score << 32) | (long)fingerprint;
        if (packed < 4294967296L) return 3;
        Console.WriteLine(packed);
        Console.WriteLine((int)fingerprint);
        return 0;
    }
}
