// The matching declaration is generated from Rust. Both transports already
// decode the successful JSON, so large image responses are never copied here.
export async function call(send, method, payload) {
  try { return await send(method, payload); }
  catch (error) { throw error instanceof Error ? error.message : String(error); }
}
