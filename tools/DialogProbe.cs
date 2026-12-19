using System;
#if WPF
using System.Windows;
#else
using System.Windows.Forms;
#endif
class DialogProbe {
    [STAThread]
    static int Main() {
#if WPF
        var result = MessageBox.Show("Continue with the document?", "WPF document", MessageBoxButton.OKCancel);
        if (result != MessageBoxResult.Cancel) return 7;
#else
        var result = MessageBox.Show("Continue with the document?", "WinForms document", MessageBoxButtons.OKCancel);
        if (result != DialogResult.Cancel) return 7;
#endif
#if WPF
        var app = new Application();
        var window = new Window();
        window.Title = "WPF editor";
        var field = new System.Windows.Controls.TextBox();
        window.Content = field;
#else
        var window = new Form();
        window.Text = "WinForms editor";
        var field = new TextBox();
        window.Controls.Add(field);
#endif
        field.Text = "A";
#if WPF
        app.Run(window);
#else
        Application.Run(window);
#endif
        string value = field.Text;
        Console.WriteLine(value);
        if (value.Length != 3 || value[0] != 'A' || value[1] != 'h' || value[2] != 'i') return 9;
        Console.WriteLine("HKOS_EDITOR_OK");
        Console.WriteLine("HKOS_MANAGED_CANCEL_OK");
        return 0;
    }
}
