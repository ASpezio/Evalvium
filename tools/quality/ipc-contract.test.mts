// Compile-time transport contract examples, including regressions that must not compile.
import {call, type Transport, type Commands} from "../../ui/modules/ipc.mjs";
export async function examples(send: Transport) {
  const image = await call(send, "work_image", {id:"synthetic",page:0,preview:true});
  image.src.toLowerCase();
  const req: Commands["open_path"]["request"] = {path:"synthetic"};
  await call(send, "open_path", req);
  const ref = await call(send,"office_reference_view",{confirmed:true,backend:"microsoft",path:"/example.docx",source_revision:"0".repeat(64)});
  const kind: "pdf"|"image"=ref.kind;
  void kind;
  // @ts-expect-error No arbitrary external application can be passed as the backend.
  await call(send,"office_reference_view",{confirmed:true,backend:"other",path:"/example.docx",source_revision:"0".repeat(64)});
  // @ts-expect-error Removed desktop backends must not be callable.
  await call(send,"office_reference_view",{confirmed:true,backend:"libreoffice",path:"/example.docx",source_revision:"0".repeat(64)});
  // @ts-expect-error Opening a path requires a path, not a document ID.
  await call(send, "open_path", {id:"synthetic"});
  // @ts-expect-error The numeric page index is not a string.
  await call(send, "work_image", {id:"synthetic",page:"0"});
  // @ts-expect-error Opening an image does not produce a grade.
  image.grade;
  // @ts-expect-error Unknown commands do not pass through the typed client.
  await call(send, "work_imag", {});
}
