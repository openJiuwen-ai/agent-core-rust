/** @type {import('tailwindcss').Config} */
export default {
  content: [
    "./index.html",
    "./src/**/*.{js,ts,jsx,tsx}",
  ],
  theme: {
    extend: {
      colors: {
        bg: '#1a1a2e',
        secondary: '#16213e',
        border: '#0f3460',
        accent: '#d97706',
        'accent-hover': '#f59e0b',
        danger: '#e74c3c',
        ok: '#2ecc71',
        muted: '#888',
        text: '#eee',
        'text-muted': '#888',
      },
    },
  },
  plugins: [],
}