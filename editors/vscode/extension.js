// The VS Code extension: starts `huco lsp`, and runs programs in a terminal.
const vscode = require('vscode');
const { LanguageClient } = require('vscode-languageclient/node');

const DOWNLOAD = 'https://github.com/tgakathunderr/huco#getting-started';

let client;

const hucoPath = () => vscode.workspace.getConfiguration('huco').get('path') || 'huco';

async function start() {
  const server = { command: hucoPath(), args: ['lsp'] };
  const options = { documentSelector: [{ scheme: 'file', language: 'huco' }, { scheme: 'untitled', language: 'huco' }] };
  const starting = new LanguageClient('huco', 'HUCO', server, options);
  try {
    await starting.start();
    client = starting;
  } catch (error) {
    starting.outputChannel.appendLine(String(error));
    await offerDownload();
  }
}

async function stop() {
  const stopping = client;
  client = undefined;
  await stopping?.stop();
}

async function offerDownload() {
  const how = 'How to install it';
  const settings = 'Say where it is';
  const chosen = await vscode.window.showWarningMessage(`HUCO could not be started (looked for "${hucoPath()}"). Colours work without it.`, how, settings);
  if (chosen === how) await vscode.env.openExternal(vscode.Uri.parse(DOWNLOAD));
  if (chosen === settings) await vscode.commands.executeCommand('workbench.action.openSettings', 'huco.path');
}

// The terminal gets the program's name through its environment, so nothing in the
// name is ever read as a command.
const SHELL = process.platform === 'win32'
  ? { shellPath: 'powershell.exe', shellArgs: ['-NoLogo', '-NoProfile', '-Command', "& $env:HUCO_PROGRAM run $env:HUCO_FILE; Write-Host; Read-Host 'Press Enter to close'"] }
  : { shellPath: '/bin/sh', shellArgs: ['-c', '"$HUCO_PROGRAM" run "$HUCO_FILE"; printf "\\nPress Enter to close: "; read -r _'] };

let terminal;

/** Saves the open program and runs it, where it can ask for input. */
async function runProgram() {
  const document = vscode.window.activeTextEditor?.document;
  if (!document || document.languageId !== 'huco') return;
  if ((document.isUntitled || document.isDirty) && !(await document.save())) return;
  // Saving a new program for the first time opens it again, as a file.
  const file = vscode.window.activeTextEditor?.document.uri;
  if (file?.scheme !== 'file') return;
  terminal?.dispose();
  const env = { HUCO_PROGRAM: hucoPath(), HUCO_FILE: file.fsPath };
  terminal = vscode.window.createTerminal({ name: 'HUCO', ...SHELL, env, cwd: vscode.Uri.joinPath(file, '..') });
  terminal.show();
}

async function activate(context) {
  const restart = async () => {
    await stop();
    await start();
  };
  context.subscriptions.push(
    vscode.commands.registerCommand('huco.run', runProgram),
    vscode.commands.registerCommand('huco.restart', restart),
    vscode.workspace.onDidChangeConfiguration((event) => { if (event.affectsConfiguration('huco.path')) restart(); }),
    vscode.workspace.onDidGrantWorkspaceTrust(start),
  );
  if (vscode.workspace.isTrusted) start();
}

module.exports = { activate, deactivate: stop };
