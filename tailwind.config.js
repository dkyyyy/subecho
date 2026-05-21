/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  darkMode: "class",
  theme: {
    extend: {
      colors: {
        bg: {
          base: "#0b0d12",
          panel: "rgba(20, 23, 31, 0.72)",
          glass: "rgba(255, 255, 255, 0.06)",
        },
        accent: {
          DEFAULT: "#7c9cff",
          soft: "rgba(124, 156, 255, 0.18)",
        },
        ink: {
          primary: "#f4f6fb",
          secondary: "#a4abbd",
          muted: "#6c7385",
          divider: "rgba(255, 255, 255, 0.08)",
        },
      },
      fontFamily: {
        sans: ["Inter", "ui-sans-serif", "system-ui", "Microsoft YaHei", "sans-serif"],
        mono: ["JetBrains Mono", "ui-monospace", "monospace"],
      },
      backdropBlur: {
        xs: "2px",
      },
      borderRadius: {
        xl2: "1.25rem",
      },
      boxShadow: {
        glass: "0 8px 32px rgba(0, 0, 0, 0.36), inset 0 1px 0 rgba(255, 255, 255, 0.06)",
        accent: "0 0 0 1px rgba(124, 156, 255, 0.4), 0 8px 24px rgba(124, 156, 255, 0.18)",
      },
      keyframes: {
        "fade-up": {
          "0%": { opacity: "0", transform: "translateY(6px)" },
          "100%": { opacity: "1", transform: "translateY(0)" },
        },
      },
      animation: {
        "fade-up": "fade-up 240ms cubic-bezier(0.2, 0.7, 0.2, 1)",
      },
    },
  },
  plugins: [],
};
