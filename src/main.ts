import { createApp } from "vue";
import { createPinia } from "pinia";
// bundled locally: the CSP (default-src 'self') blocks fonts from Google's CDN
import "@fontsource-variable/open-sans";
import App from "./App.vue";

const app = createApp(App);

app.use(createPinia());
app.mount("#app");
