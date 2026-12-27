"use strict";

// Evalvium / Precision. The vector geometry below is the single source of
// truth for all editions. Recreate with: node src-tauri/icons/build-variants.js
// Check committed assets without writing: node src-tauri/icons/build-variants.js --check
// Rendering tool: sharp 0.35.6. Normal application builds use the baked files.
const fs = require("node:fs");
const path = require("node:path");
const sharp = require("sharp");
const check = process.argv.includes("--check");
if (process.argv.slice(2).some(a => a !== "--check")) throw new Error("Use only --check or no argument");
const brand = path.resolve(__dirname, "../../ui/brand");
const palette = Object.freeze({ink:"#0B0B0D", navy:"#0A1A5C", blue:"#2840FF", silver:"#C9CDD6", white:"#FFFFFF"});
// Drawn from the selected Precision unified-symbol reference, in a 199×128
// optical grid. Keep the three slanted bars and the single continuous rising
// diagonal identical in every edition. No typeface or font is needed.
const MARK = "M40 0H140L124 30H24Z M29 49H115L101 77H12Z M16 97H101V114L168 0H199L126 128H0Z";
const title = {full:"Evalvium", checking:"Evalvium — Checking", journal:"Evalvium — Journal"};
const sizes = [16,20,24,32,40,48,64,96,128,256,512,1024];
const frameSizes = [16,20,24,32,40,48,64,96,128,256];
function doc(w,h,inner,label){
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="img" aria-label="${label}">\n  ${inner}\n</svg>\n`;
}
function pathMark(fill, x, y, scale) {
  return `<path d="${MARK}" fill="${fill}" transform="translate(${x} ${y}) scale(${scale})"/>`;
}
function mark(fill, label) { return doc(199,128,`<path d="${MARK}" fill="${fill}"/>`,label); }
function circleArc(cx,cy,r){
  const at=d=>`${(cx+r*Math.cos(d*Math.PI/180)).toFixed(3)} ${(cy+r*Math.sin(d*Math.PI/180)).toFixed(3)}`;
  // 328° sweep, with a square-ended opening at the upper-left.
  return `M${at(-105)} A${r} ${r} 0 1 1 ${at(-137)}`;
}
function icon(edition, size = 1024) {
  // Small raster frames are optical masters, not merely a shrunk large PNG.
  // The monogram's vector remains unchanged; only the outer detail strokes
  // and surrounding margins are adjusted to preserve separation at 16–32px.
  const micro = size === 16, small = size <= 20, compact = size <= 32;
  let inner = `<rect x="40" y="40" width="944" height="944" rx="220" fill="${edition==='full'?palette.navy:edition==='checking'?palette.blue:palette.silver}"/>`;
  if(edition === "full") {
    inner += `\n  ${small?pathMark(palette.white,180,285,3.54):pathMark(palette.white,204,298,3.35)}`;
  } else if(edition === "checking") {
    const r=micro?350:small?345:337, sw=micro?74:small?78:compact?68:59;
    inner += `\n  <path d="${circleArc(512,506,r)}" fill="none" stroke="${palette.white}" stroke-width="${sw}" stroke-linecap="butt"/>`;
    inner += `\n  ${micro?pathMark(palette.white,266,320,2.44):small?pathMark(palette.white,279,350,2.44):compact?pathMark(palette.white,296,363,2.28):pathMark(palette.white,311,369,2.16)}`;
  } else {
    const x=micro?224:small?241:254,y=micro?160:small?177:186,w=micro?640:small?638:602,h=micro?704:small?674:660,sw=micro?64:small?56:compact?47:38;
    inner += `\n  <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="80" fill="none" stroke="${palette.navy}" stroke-width="${sw}"/>`;
    const bind=micro?[128,256,224,96,208]:small?[132,290,206,86,184]:compact?[139,294,190,84,184]:[144,292,184,86,184];
    const [bx,by,bw,bh,step]=bind;
    for(let i=0;i<3;i++)inner += `\n  <rect x="${bx}" y="${by+i*step}" width="${bw}" height="${bh}" rx="${bh/2}" fill="${palette.navy}"/>`;
    inner += `\n  ${micro?pathMark(palette.navy,320,320,2.44):small?pathMark(palette.navy,342,350,2.43):compact?pathMark(palette.navy,367,361,2.23):pathMark(palette.navy,381,372,2.04)}`;
  }
  return doc(1024,1024,inner,title[edition]);
}
function write(file, value) {
  const data = Buffer.isBuffer(value) ? value : Buffer.from(value,"utf8");
  if(check) {
    if(!fs.existsSync(file)||!data.equals(fs.readFileSync(file))) throw new Error(`Not reproducible: ${file}`);
  } else {
    fs.mkdirSync(path.dirname(file),{recursive:true});
    fs.writeFileSync(file,data);
  }
}
function ico(frames) {
  // Standard multi-image ICO with PNG-compressed RGBA frames. The 256px
  // dimension is encoded as zero per ICONDIR. Includes the 125/150/200% DPI
  // variants (20/24/40px), not only the conventional 16/32/48/256.
  const header = Buffer.alloc(6 + frames.length*16);
  header.writeUInt16LE(1,2); header.writeUInt16LE(frames.length,4);
  let offset=header.length;
  frames.forEach(([n,png],i)=>{
    const p=6+i*16;
    header[p]=header[p+1]=n===256?0:n;
    header.writeUInt16LE(1,p+4);header.writeUInt16LE(32,p+6);
    header.writeUInt32LE(png.length,p+8);header.writeUInt32LE(offset,p+12);offset+=png.length;
  });
  return Buffer.concat([header,...frames.map(f=>f[1])]);
}
function icns(frames) {
  // Native Retina representation types, keeping actual PNG bytes rather than
  // wrapping resized base bitmaps. Generic 16/32/64/128/256/512/1024 plus @2x.
  const kinds=[["icp4",16],["icp5",32],["icp6",64],["ic07",128],["ic08",256],["ic09",512],["ic10",1024],
    ["ic11",32],["ic12",64],["ic13",256],["ic14",512]];
  const blocks=kinds.map(([kind,n])=>{
    const png=frames.get(n),h=Buffer.alloc(8);h.write(kind,0,"ascii");h.writeUInt32BE(png.length+8,4);
    return Buffer.concat([h,png]);
  });
  const head=Buffer.alloc(8);head.write("icns",0,"ascii");head.writeUInt32BE(blocks.reduce((n,b)=>n+b.length,8),4);
  return Buffer.concat([head,...blocks]);
}
async function generate(edition) {
  const dir=edition==="full"?__dirname:path.join(__dirname,edition);
  const source=icon(edition);
  write(path.join(dir,"icon.svg"),source);
  write(path.join(brand,`${edition}.svg`),source);
  const frames=new Map();
  for(const n of sizes) {
    // Render the corresponding optical vector at 4× then downsample with a
    // fixed Lanczos kernel. No random effects or metadata enter the output.
    const svg=Buffer.from(icon(edition,n).replace('width="1024" height="1024"',`width="${n*4}" height="${n*4}"`));
    const {data,info}=await sharp(svg).resize(n,n,{kernel:"lanczos3"}).ensureAlpha().raw().toBuffer({resolveWithObject:true});
    // Remove sub-visible filter ringing outside the tile and canonicalize its
    // transparent RGB. Do not quantize the mark, edge or palette.
    for(let i=0;i<data.length;i+=4)if(data[i+3]<=4)data.fill(0,i,i+4);
    frames.set(n,await sharp(data,{raw:{width:info.width,height:info.height,channels:4}}).png({compressionLevel:9,adaptiveFiltering:false,palette:false}).toBuffer());
  }
  write(path.join(dir,"icon.png"),frames.get(1024));
  for(const [name,n] of [["32x32.png",32],["128x128.png",128],["128x128@2x.png",256]]) write(path.join(dir,name),frames.get(n));
  write(path.join(dir,"icon.ico"),ico(frameSizes.map(n=>[n,frames.get(n)])));
  write(path.join(dir,"icon.icns"),icns(frames));
}
(async()=>{
  const ink=mark(palette.ink,"Evalvium symbol"), white=mark(palette.white,"Evalvium symbol");
  write(path.join(__dirname,"mark.svg"),ink);
  write(path.join(brand,"mark.svg"),ink);
  write(path.join(brand,"mark-inverse.svg"),white);
  for(const edition of ["full","checking","journal"])await generate(edition);
  console.log(check?"All Precision assets match.":"Generated Precision assets for three editions.");
})().catch(err=>{console.error(err);process.exitCode=1;});
