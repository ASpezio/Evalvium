import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import vm from "node:vm";
import {officeChart} from "../ui/modules/checking/office-charts.mjs";
import {orderExport} from "../ui/modules/checking/ppt-reference.mjs";

// Exercise the production locale in Node without a WebView, external service, or personal documents.
vm.runInThisContext(fs.readFileSync(new URL("../ui/i18n.js",import.meta.url),"utf8"));
const escape=s=>s.replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;");
test("preview labels and validation errors follow the UI language; titles, file names and values do not",()=>{
  const chart={title:"Файл <файл>",type:"pie",series:[{name:"Имя студента",cats:["Сохранить"],vals:[2.5]}]};
  const orig=JSON.stringify(chart),files=[new File(["2"],"Слайд2.png"),new File(["1"],"Слайд1.png")];
  try{
    for(const [lang,label,decimal,error] of [["en","chart","2.5","Choose all PNGs"],["ru","диаграмма","2,5","Выберите все PNG"]]){
      PVI18n.setLanguage(lang);
      assert.match(officeChart(null,400,225,escape),new RegExp(">"+label+"<"));
      const svg=officeChart(chart,400,225,escape);
      assert.ok(svg.includes("Файл &lt;файл&gt;")&&svg.includes("Сохранить: "+decimal));
      assert.equal(JSON.stringify(chart),orig);
      assert.deepEqual(orderExport(files,2),[files[1],files[0]]);
      assert.equal(files[1].name,"Слайд1.png");
      assert.throws(()=>orderExport(files,5),e=>e.message.startsWith(error));
    }
  }finally{PVI18n.setLanguage("ru");}
});
