"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {checkedFiles,checkSets} = require("./checkjs-ratchet.cjs");
const {test} = require("node:test");
test("coverage cannot be exchanged, removed, duplicated, or added without locking it in", () => {
  assert.throws(() => checkSets(["b"],["b"],["a"]), /удалён файл/);
  assert.throws(() => checkSets(["b"],["a","b"],["a"]), /больше не проверяется/);
  assert.throws(() => checkSets(["b","a"],["a"],["a"]), /Добавьте/);
  assert.throws(() => checkSets(["a"],["a","a"],[]), /Неверный перечень/);
  checkSets(["a","b"],["a","b"],["a"]);
});
test("actual transitive JS and compiler-recognised suppressions are respected", () => {
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),"checkjs-"));
  try {
    const config=path.join(dir,"tsconfig.json"), ui=path.join(dir,"ui");
    fs.mkdirSync(ui);
    fs.writeFileSync(path.join(ui,"a.mjs"),'import "./b.mjs";');
    const write = extra => fs.writeFileSync(config,JSON.stringify({files:["ui/a.mjs"], compilerOptions:{strict:true,allowJs:true,checkJs:true,noEmit:true,...extra}}));
    write({});
    for (const source of ['"// @ts-ignore";','"/* @ts-nocheck */";']) {
      fs.writeFileSync(path.join(ui,"b.mjs"),source);
      assert.deepEqual(checkedFiles(config,dir),["ui/a.mjs","ui/b.mjs"]);
    }
    for (const source of ["// @ts-nocheck\nexport const a=1;","// @ts-ignore\nfalse();","/* @ts-expect-error */\nfalse();"]) {
      fs.writeFileSync(path.join(ui,"b.mjs"),source);
      assert.throws(() => checkedFiles(config,dir), /директивой/);
    }
    for (const change of [{strict:false},{checkJs:false},{noCheck:true},{noImplicitAny:false},{strictNullChecks:false}]) {
      write(change);
      assert.throws(() => checkedFiles(config,dir), /Требуется|Недопустим|Отключена/);
    }
  } finally { fs.rmSync(dir,{recursive:true,force:true}); }
});
