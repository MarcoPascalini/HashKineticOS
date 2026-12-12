using System;
using System.Threading;
using System.Threading.Tasks;
using System.Security.Cryptography;
using System.Text;
class Program {
    static int Main() {
        int count = 0;
        Parallel.For(0, 10000, _ => Interlocked.Increment(ref count));
        if (count != 10000) return 1;
        var tls = new ThreadLocal<int>(() => 7);
        var t = new Thread(() => tls.Value = 42); t.Start(); t.Join();
        if (tls.Value != 7) return 2;
        var hash = Convert.ToHexString(SHA256.HashData(Encoding.ASCII.GetBytes("abc")));
        if (hash != "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD") return 3;
        Console.WriteLine("DOTNET PASS"); return 0;
    }
}
