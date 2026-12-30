"use strict";

// Считаем реально загруженные компилятором файлы, в том числе транзитивные
// импорты. Счётчик без имён позволил бы незаметно заменить типизированный экран.
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const ts = require("typescript");
const root = path.resolve(__dirname, "../..");
const baselineFile = "tools/quality/checkjs-files.json";

function checkedFiles(project, sourceRoot) {
  const format = d => ts.flattenDiagnosticMessageText(d.messageText, "\n");
  const config = ts.readConfigFile(project, ts.sys.readFile);
  if (config.error) throw Error(format(config.error));
  const parsed = ts.parseJsonConfigFileContent(config.config, ts.sys, path.dirname(project));
  if (parsed.errors.length) throw Error(parsed.errors.map(format).join("\n"));
  const opts = parsed.options;
  // strict:true допускает явное переопределение каждой вложенной опции.
  for (const name of ["strict", "allowJs", "checkJs", "noEmit"]) {
    if (opts[name] !== true) throw Error("Требуется " + name + ": true");
  }
  if (opts.noCheck) throw Error("Недопустим noCheck");
  for (const option of ts.optionDeclarations.filter(option => option.strictFlag)) {
    if (opts[option.name] === false) throw Error("Отключена строгая проверка: " + option.name);
  }

  const program = ts.createProgram(parsed.fileNames, opts);
  const files = [];
  for (const source of program.getSourceFiles()) {
    const name = path.relative(sourceRoot, source.fileName).split(path.sep).join("/");
    if (source.isDeclarationFile || !/^ui\/.*\.(?:mjs|cjs|js)$/.test(name)) continue;
    // Свойства разбора фиксированной версии TS: литерал с текстом директивы
    // не считается директивой; многострочные комментарии распознаёт сам TS.
    if (source.checkJsDirective?.enabled === false || source.commentDirectives?.length)
      throw Error(name + ": нельзя отключать проверку директивой TypeScript");
    files.push(name);
  }
  if (!files.length) throw Error("Нет проверяемых файлов интерфейса");
  return files.sort();
}

function checkSets(files, current, previous) {
  for (const list of [current, previous]) {
    if (!Array.isArray(list) || list.some(x => typeof x !== "string") || new Set(list).size !== list.length)
      throw Error("Неверный перечень файлов checkJs");
  }
  for (const name of previous) if (!current.includes(name)) throw Error("Из прежнего покрытия удалён файл: " + name);
  for (const name of current) if (!files.includes(name)) throw Error("Файл больше не проверяется: " + name);
  for (const name of files) if (!current.includes(name)) throw Error("Добавьте в " + baselineFile + ": " + name);
}
function previousSet(base) {
  if (!base) return [];
  if (!/^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(base)) throw Error("Неизвестный формат базового коммита");
  const git = (...args) => execFileSync("git", args, {cwd:root, encoding:"utf8"});
  // При первом внедрении файла ещё нет. Отсутствующий КОММИТ — ошибка,
  // иначе недокачанная история PR незаметно отключила бы ратчет.
  git("cat-file", "-e", base + "^{commit}");
  if (!git("ls-tree", "--name-only", base, "--", baselineFile).trim()) return [];
  return JSON.parse(git("show", base + ":" + baselineFile));
}
if (require.main === module) {
  try {
    const files = checkedFiles(path.join(__dirname, "tsconfig.json"), root);
    checkSets(files, JSON.parse(fs.readFileSync(path.join(root, baselineFile), "utf8")), previousSet(process.env.CHECKJS_BASE));
    console.log("Строгий checkJs: " + files.length + " файлов UI, прежнее покрытие сохранено.");
  } catch (e) { console.error(e.message); process.exitCode = 1; }
}
module.exports = {checkedFiles, checkSets};
