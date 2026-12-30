export default defineEventHandler(async (event) => { const b = await readBody(event); return { ok: true, title: b.title } })
