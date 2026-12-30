export default defineNuxtRouteMiddleware((to) => {
  const user = useCookie('user')
  if (!user.value) return navigateTo('/login')
})
