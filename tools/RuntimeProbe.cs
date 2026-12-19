using System;
using System.Threading;
using System.Threading.Tasks;

namespace HKOS.Tests {
    static class RuntimeProbe {
        static int value;
        static int worker;
        static void Set() {
            worker = Environment.CurrentManagedThreadId;
            value = 40;
        }
        static void Add() { value += 2; }
        static void Complete() { value += 5; }
        static async Task RunAsync() {
            value += 1;
            await Task.Delay(50);
            value += 2;
            await Task.Delay(10);
            value += 4;
        }
        static async Task OuterAsync() {
            await RunAsync();
            value += 8;
        }
        public static string Report() {
            value += 3;
            return "HKOS_INVOKE_OK";
        }
        static int Main() {
            Type t = typeof(RuntimeProbe);
            Console.WriteLine(t.FullName);
            Console.WriteLine(t.Name);
            Console.WriteLine(t.Namespace);
            Console.WriteLine(typeof(int).FullName);
            int main = Environment.CurrentManagedThreadId;
            var thread = new Thread(new ThreadStart(Set));
            thread.Start();
            thread.Join();
            if (worker == main || value != 40) return 1;
            var task = Task.Run(new Action(Add));
            task.Wait();
            task.Wait();
            if (value != 42 || Environment.CurrentManagedThreadId != main) return 2;
            var delay = Task.Delay(20);
            var awaiter = delay.GetAwaiter();
            awaiter.OnCompleted(new Action(Complete));
            awaiter.GetResult();
            if (!awaiter.IsCompleted) return 4;
            for (int i=0; i<100 && value!=47; ++i) Thread.Sleep(1);
            if (value != 47) return 5;
            delay.Wait();
            if (!delay.IsCompleted) return 3;
            var pending = OuterAsync();
            if (value != 48) return 6;
            pending.Wait();
            if (value != 62) return 7;
            var method = t.GetMethod("Report");
            Console.WriteLine(method.Name);
            Console.WriteLine(method.DeclaringType.FullName);
            Console.WriteLine(method.Invoke(null, null));
            if (value != 65) return 8;
            Console.WriteLine("HKOS_ASYNC_OK");
            Console.WriteLine("HKOS_RUNTIME_OK");
            return 0;
        }
    }
}
