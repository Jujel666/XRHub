' Starts XR Hub agent without a window. Put a copy into the Startup folder.
Set fso = CreateObject("Scripting.FileSystemObject")
Set sh = CreateObject("WScript.Shell")
agent = fso.GetParentFolderName(WScript.ScriptFullName) & "\agent.py"
If Not fso.FileExists(agent) Then agent = "C:\Users\smotr\Downloads\XRHubAgent\agent.py"
cmd = "cmd /c (where pyw >nul 2>&1 && pyw """ & agent & """) || pythonw """ & agent & """"
sh.Run cmd, 0, False
