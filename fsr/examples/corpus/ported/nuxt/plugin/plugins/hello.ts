export default defineNuxtPlugin(() => ({ provide: { hello: (name: string) => `Hello ${name}` } }))
