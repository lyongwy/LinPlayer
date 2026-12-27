using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
using SharpCompress.Archives;
using System.Text.RegularExpressions;

internal static class Program {
    [STAThread]
    static int Main(string[] args) {
        ApplicationConfiguration.Initialize();
        if (args.Length != 2 || !Uri.TryCreate(args[0],UriKind.Absolute,out var url) ||
            !Allowed(url) || !int.TryParse(args[1],out int ep)) return 2;
        using var form = new Form { Text="LinPlayer · SubHD  |  请在网页下载字幕，完成后将自动加载", Width=930, Height=760,
            StartPosition=FormStartPosition.CenterScreen };
        int result=1;
        var data=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"LinPlayer","SubHDView");
        var web=new WebView2 {Dock=DockStyle.Fill};
        form.Controls.Add(web);
        CoreWebView2DownloadOperation? pending=null;
        form.FormClosing+=(_,_)=>{if(pending?.State==CoreWebView2DownloadState.InProgress)pending.Cancel();};
        form.Shown+=async (_,_)=>{
            try{
                var env=await CoreWebView2Environment.CreateAsync(null,data);
                async Task Setup(WebView2 view){
                    await view.EnsureCoreWebView2Async(env);
                    var core=view.CoreWebView2;
                    core.Settings.AreHostObjectsAllowed=false;
                    core.Settings.IsWebMessageEnabled=false;
                    core.NavigationStarting+=(_,a)=>{ if(a.Uri!="about:blank" && (!Uri.TryCreate(a.Uri,UriKind.Absolute,out var target)||!Allowed(target)))a.Cancel=true;};
                    core.PermissionRequested+=(_,a)=>a.State=CoreWebView2PermissionState.Deny;
                    core.NewWindowRequested+=async (_,a)=>{
                        using var defer=a.GetDeferral();
                        a.Handled=true;
                        if(!a.IsUserInitiated || form.Controls.Count>=4)return;
                        var popup=new WebView2 {Dock=DockStyle.Fill};
                        try{
                            form.Controls.Add(popup);
                            await Setup(popup);
                            a.NewWindow=popup.CoreWebView2;
                            popup.BringToFront();
                            popup.CoreWebView2.WindowCloseRequested+=(_,_)=>popup.Dispose();
                        }catch{popup.Dispose();}
                    };
                    core.DownloadStarting+=(_,a)=>{
                        var op=a.DownloadOperation;
                        string ext=Path.GetExtension(a.ResultFilePath).ToLowerInvariant();
                        if(pending!=null || !Allowed(new Uri(core.Source)) ||
                          !(IsSub(ext)||ext is ".zip" or ".rar" or ".7z") || op.TotalBytesToReceive>MaxArchive){
                            a.Cancel=true;form.Text="仅支持字幕或不超过 32 MiB 的 ZIP、RAR、7z";return;
                        }
                        pending=op;
                        var target=Path.GetFullPath("incoming"+ext);
                        a.ResultFilePath=target;
                        a.Handled=true;
                        form.Text="LinPlayer · 正在下载字幕";
                        op.BytesReceivedChanged+=(_,_)=>{if(op.BytesReceived>MaxArchive)op.Cancel();};
                        op.StateChanged+=async (_,_)=>{
                            if(op.State==CoreWebView2DownloadState.InProgress || form.IsDisposed)return;
                            try{
                                if(op.State!=CoreWebView2DownloadState.Completed)throw new IOException();
                                await Task.Run(()=>Extract(target,ep));
                                result=0;
                            }catch{result=3;}
                            if(!form.IsDisposed)form.Close();
                        };
                    };
                }
                await Setup(web);
                web.Source=url;
            }catch{result=2;form.Close();}
        };
        Application.Run(form);return result;
    }
    static bool Allowed(Uri u)=>u.Scheme=="https" && u.IsDefaultPort && (u.Host=="subhd.tv" || u.Host.EndsWith(".subhd.tv"));
    const long MaxArchive=32*1024*1024, MaxFile=5*1024*1024;
    static bool IsSub(string ext)=>ext is ".srt" or ".ass" or ".ssa" or ".vtt";
    internal static void Extract(string file,int ep){
        if(new FileInfo(file).Length>MaxArchive)throw new InvalidDataException();
        void Save(Stream input,string ext){
            using var dest=new FileStream("selected"+ext,FileMode.CreateNew,FileAccess.Write);
            byte[] buf=new byte[65536];
            int n;
            while((n=input.Read(buf,0,buf.Length))>0){
                if(dest.Position+n>MaxFile)throw new InvalidDataException();
                dest.Write(buf,0,n);
            }
        }
        var ext=Path.GetExtension(file).ToLowerInvariant();
        if(IsSub(ext)){using var fs=File.OpenRead(file);Save(fs,ext);return;}
        using var archive=ArchiveFactory.OpenArchive(file);
        var entries=archive.Entries.Take(1001).ToArray();
        if(entries.Length>1000 || entries.Sum(x=>x.Size)>128L*1024*1024)throw new InvalidDataException();
        var subs=entries.Where(x=>!x.IsDirectory && !x.IsEncrypted && x.LinkTarget==null && x.Size>0 && x.Size<=MaxFile &&
            IsSub(Path.GetExtension(x.Key??"").ToLowerInvariant())).ToArray();
        var match=new Regex(@"(?:S\d+E|EP?|第|^|[\s._\[-])0*"+ep+@"(?:v\d+)?(?:$|[ ._\]-]|集|話)",RegexOptions.IgnoreCase);
        var choices=subs.Where(x=>ep<=0||subs.Length==1||match.IsMatch(Path.GetFileName(x.Key!)))
            .OrderByDescending(x=>Regex.IsMatch(x.Key!,@"简|CHS|zh[-_.]?CN|sc\b",RegexOptions.IgnoreCase)).ToList();
        if(choices.Count==0)throw new InvalidDataException();
        var chosen=choices[0];
        using var stream=chosen.OpenEntryStream();
        Save(stream,Path.GetExtension(chosen.Key!).ToLowerInvariant());
    }
}