// Runs inside VS Code against a real `huco`: see README.md.
const assert = require('node:assert/strict');
const { existsSync, mkdtempSync, readFileSync, writeFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const vscode = require('vscode');

const PATIENCE_MS = 20_000;

async function until(what, get) {
  const end = Date.now() + PATIENCE_MS;
  while (Date.now() < end) {
    const found = await get();
    if (found) return found;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`never happened: ${what}`);
}

exports.run = async () => {
  await vscode.workspace.getConfiguration('huco').update('path', process.env.HUCO_EXE, vscode.ConfigurationTarget.Global);
  const folder = mkdtempSync(join(tmpdir(), 'huco-vscode-'));
  const file = join(folder, "it's $(a) try.huco");
  writeFileSync(file, 'set price to 10\nif price is over 5:\n  say price\nsave "{price}" to file "made.txt"\n');
  const document = await vscode.workspace.openTextDocument(file);
  await vscode.window.showTextDocument(document);
  assert.equal(document.languageId, 'huco');

  const problems = await until('a problem is shown', () => {
    const found = vscode.languages.getDiagnostics(document.uri);
    return found.length > 0 && found;
  });
  assert.match(problems[0].message, /is more than/);

  const fix = new vscode.WorkspaceEdit();
  fix.replace(document.uri, new vscode.Range(1, 12, 1, 16), 'more than');
  assert.ok(await vscode.workspace.applyEdit(fix));
  await until('the problem goes away', () => vscode.languages.getDiagnostics(document.uri).length === 0);

  const edits = await vscode.commands.executeCommand('vscode.executeFormatDocumentProvider', document.uri, { tabSize: 4, insertSpaces: true });
  const tidy = new vscode.WorkspaceEdit();
  tidy.set(document.uri, edits);
  assert.ok(await vscode.workspace.applyEdit(tidy));
  assert.match(document.getText(), /^ {4}say price/m);
  const hover = await vscode.commands.executeCommand('vscode.executeHoverProvider', document.uri, new vscode.Position(0, 5));
  assert.ok(hover.length > 0);

  await vscode.window.showTextDocument(document);
  await vscode.commands.executeCommand('huco.run');
  const made = join(folder, 'made.txt');
  await until('the program runs', () => existsSync(made) && readFileSync(made, 'utf8') === '10');
};
