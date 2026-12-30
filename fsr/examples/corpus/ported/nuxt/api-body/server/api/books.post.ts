export default defineEventHandler(async (event) => {
  const body = await readBody<{ title: string }>(event)
  if (!body.title) throw createError({ statusCode: 400, statusMessage: 'A title is needed' })
  setResponseStatus(event, 201)
  return { id: 1, title: body.title }
})
