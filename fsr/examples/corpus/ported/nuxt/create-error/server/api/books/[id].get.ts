const books = [{ id: 1, title: 'Dune' }]
export default defineEventHandler((event) => {
  const book = books.find((b) => b.id === Number(getRouterParam(event, 'id')))
  if (!book) throw createError({ statusCode: 404, statusMessage: 'No such book' })
  return book
})
