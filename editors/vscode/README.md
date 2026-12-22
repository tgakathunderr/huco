# HUCO for VS Code

[HUCO](https://github.com/tgakathunderr/huco) is a programming language in plain English that anyone can read and write. With this extension VS Code gives you:

- colours for `.huco` files;
- problems as you type, explained in English, with what to write instead;
- types on hover, completion, and going to where a phrase is defined;
- **Format Document**, which lays a program out the standard way;
- a **Run** button at the top right of a program.

Colours work on their own. For the rest, [install HUCO](https://github.com/tgakathunderr/huco#getting-started) and put its folder on your `PATH`, or say where the program is in the setting `huco.path`.

You can also try HUCO [in your browser](https://tgakathunderr.github.io/huco/), with nothing to install.

## Working on the extension

```powershell
npm ci
npm test
npm run package
code --install-extension huco.vsix
```

To test it inside VS Code with a real `huco`:

```powershell
npm run build
$env:HUCO_EXE = "$PWD\..\..\compiler\target\release\huco.exe"
$code = "$env:LOCALAPPDATA\Programs\Microsoft VS Code\Code.exe"
$test = "$env:TEMP\huco-vscode-test"
$arguments = "--user-data-dir `"$test`" --extensions-dir `"$test\none`" --disable-workspace-trust --extensionDevelopmentPath=`"$PWD`" --extensionTestsPath=`"$PWD\test\integration.js`""
(Start-Process $code $arguments -Wait -PassThru).ExitCode   # 0 when it works
```
