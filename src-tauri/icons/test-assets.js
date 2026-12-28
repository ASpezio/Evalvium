"use strict";
// Decode every real payload frame (not just filenames or container headers).
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const sharp = require("sharp");
const root = __dirname;
const brand = path.resolve(root,"../../ui/brand");
const signature=Buffer.from([137,80,78,71,13,10,26,10]);
const icoSizes=[16,20,24,32,40,48,64,96,128,256];
function read(dir,name){return fs.readFileSync(path.join(dir,name));}
async function verifyPng(data,n){
  assert(data.subarray(0,8).equals(signature));
  const meta=await sharp(data).metadata();
  assert.equal(meta.width,n);assert.equal(meta.height,n);assert.equal(meta.hasAlpha,true);
  const image=await sharp(data).raw().toBuffer({resolveWithObject:true});
  assert.equal(image.info.channels,4);
  assert.equal(image.data[3],0,"top-left corner must be transparent");
  assert.equal(image.data[(Math.floor(n/2)*n+Math.floor(n/2))*4+3],255,"center must be opaque");
}
function geometry(data){const m=data.toString().match(/<path d="(M40 0H140[^\"]+)"/);assert(m);return m[1];}
(async()=>{
  const shape=geometry(read(brand,"mark.svg"));
  assert.equal(geometry(read(brand,"mark-inverse.svg")),shape);
  for(const [edition,color] of [["full",[10,26,92]],["checking",[40,64,255]],["journal",[201,205,214]]]){
    const dir=edition==="full"?root:path.join(root,edition);
    const vector=read(dir,"icon.svg");assert(vector.equals(read(brand,edition+".svg")));assert.equal(geometry(vector),shape);
    const png=read(dir,"icon.png");await verifyPng(png,1024);
    const raw=await sharp(png).raw().toBuffer();assert.deepEqual([...raw.subarray((512*1024+102)*4,(512*1024+102)*4+4)],[...color,255]);
    const ico=read(dir,"icon.ico");assert.equal(ico.readUInt16LE(0),0);assert.equal(ico.readUInt16LE(2),1);assert.equal(ico.readUInt16LE(4),icoSizes.length);
    const frames=new Map();let offset=6+16*icoSizes.length;
    for(let i=0;i<icoSizes.length;i++){
      const p=6+16*i,n=icoSizes[i],size=ico.readUInt32LE(p+8);
      assert.equal(ico[p]||256,n);assert.equal(ico[p+1]||256,n);
      assert.equal(ico.readUInt16LE(p+4),1);assert.equal(ico.readUInt16LE(p+6),32);assert.equal(ico.readUInt32LE(p+12),offset);
      const data=ico.subarray(offset,offset+size);await verifyPng(data,n);frames.set(n,data);offset+=size;
    }
    assert.equal(offset,ico.length);
    for(const [n,file] of [[32,"32x32.png"],[128,"128x128.png"],[256,"128x128@2x.png"]])assert(frames.get(n).equals(read(dir,file)));
    console.log(`${edition}: palette, common vector, ${frames.size} decoded ICO frames, 4 PNGs OK`);
  }
})().catch(err=>{console.error(err);process.exitCode=1;});
