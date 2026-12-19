using System;
static class SumSquares {
    static int Sum(int limit) {
        int total = 0;
        for (int i = 1; i <= limit; i++) total += i * i;
        return total;
    }
    static int Main(string[] args) {
        if (args.Length == 0) {
            Console.WriteLine(Sum(100));
            return 0;
        }
        string input = args[0];
        if (input == "--binary") {
            byte[] data = new byte[1024];
            int[] counts = new int[256];
            for (int j=0; j<data.Length; j++) data[j]=(byte)j;
            System.IO.File.WriteAllBytes(@"C:\tmp\apps\binary.dat",data);
            byte[] back = System.IO.File.ReadAllBytes("/tmp/apps/./binary.dat");
            if (back.Length!=data.Length) return 11;
            for (int j=0; j<back.Length; j++) {
                if (back[j]!=data[j]) return 12;
                counts[back[j]]=counts[back[j]]+1;
            }
            for (int j=0; j<counts.Length; j++) if (counts[j]!=4) return 13;
            Console.WriteLine("HKOS_CLR_BINARY_OK");
            return 0;
        }
        if (input == "--write") {
            string path=@"C:\tmp\apps\roundtrip.txt";
            System.IO.File.WriteAllText(path,"replace this longer text");
            System.IO.File.WriteAllText("/tmp/apps/roundtrip.txt","alpha");
            System.IO.File.AppendAllText("../../tmp/apps/roundtrip.txt"," beta");
            if (System.IO.File.ReadAllText(path)!="alpha beta") return 9;
            string sample=System.IO.File.ReadAllText("/tmp/apps/sample.txt");
            System.IO.File.WriteAllText(path,sample);
            for (int i=0;i<6;i++) System.IO.File.AppendAllText(path,System.IO.File.ReadAllText(path));
            string large=System.IO.File.ReadAllText("/tmp/apps/roundtrip.txt");
            if (large.Length!=sample.Length*64 || large.Length<=65536) return 10;
            Console.WriteLine("HKOS_CLR_WRITE_OK");
            return 0;
        }
        if (input == "--read") {
            if (!System.IO.File.Exists(@"C:\tmp\apps\sample.txt")) return 5;
            if (System.IO.File.Exists("/tmp/apps/no-such-file.txt")) return 6;
            string text=System.IO.File.ReadAllText("/tmp/apps/sample.txt");
            if (text.Length < 100 || text != System.IO.File.ReadAllText(@"C:\tmp/apps\.\sample.txt")) return 7;
            if (text != System.IO.File.ReadAllText("../../tmp/apps/sample.txt")) return 8;
            Console.WriteLine("HKOS_CLR_PATH_READ_OK");
            return 0;
        }
        if (input == "--paths") {
            Console.WriteLine(System.IO.Path.GetFileName(@"D:\Data Files\archive.tar.gz"));
            Console.WriteLine(System.IO.Path.GetExtension("/home/user/archive.tar.gz"));
            Console.WriteLine(System.IO.Path.GetFileNameWithoutExtension(@"C:\data/mixed.case.txt"));
            return 0;
        }
        int n = 0;
        if (String.IsNullOrEmpty(input)) return 3;
        if (input == "--help") {
            Console.WriteLine("SumSquares number label");
            return 0;
        }
        if (args.Length != 2) return 2;
        for (int i = 0; i < input.Length; i++) {
            int digit = input[i] - '0';
            if (digit < 0 || digit > 9 || n > 99) return 3;
            n = n * 10 + digit;
        }
        if (args[1] != "quiet") Console.WriteLine("Result for " + args[1]);
        Console.WriteLine(Sum(n));
        return 0;
    }
}
