#!/usr/bin/env node
// Renders the SVG favicon, PNG favicon, Apple touch icon, and PWA icons from
// the vector mark in src/lib/brand-mark.js. Browser favicons use a transparent
// full-bleed mark; installable app icons sit on the night ground.

import sharp from 'sharp'
import fs from 'node:fs/promises'
import path from 'node:path'
import { crc32 } from 'node:zlib'
import { BRAND_COLORS, renderBrandMarkSvg } from '../src/lib/brand-mark.js'

const publicDir = path.resolve(process.cwd(), 'public')
// Provenance travels inside each PNG (a tEXt chunk read by Impeccable's asset scan).
const PROVENANCE = 'Rendered by apps/web/scripts/generate-all-icons.mjs from the vector mark in apps/web/src/lib/brand-mark.js; no image model.'

function withTextChunk(png, keyword, text) {
  const data = Buffer.from(`${keyword}\0${text}`, 'latin1')
  const chunk = Buffer.alloc(12 + data.length)
  chunk.writeUInt32BE(data.length, 0)
  chunk.write('tEXt', 4, 'latin1')
  data.copy(chunk, 8)
  chunk.writeUInt32BE(crc32(chunk.subarray(4, 8 + data.length)), 8 + data.length)
  // IEND is always the final 12 bytes; text chunks go just before it.
  const iend = png.length - 12
  return Buffer.concat([png.subarray(0, iend), chunk, png.subarray(iend)])
}

// radius 0 = full bleed (iOS rounds its own icon; maskable icons keep the mark
// inside the 80% safe circle using padding).
const ICONS = [
  { file: 'favicon.png', size: 32, bg: null, radius: 0, padding: 0 },
  { file: 'apple-touch-icon.png', size: 180, bg: BRAND_COLORS.ground, radius: 0, padding: 14 },
  { file: 'pwa-192x192.png', size: 192, bg: BRAND_COLORS.ground, radius: 42, padding: 14 },
  { file: 'pwa-512x512.png', size: 512, bg: BRAND_COLORS.ground, radius: 112, padding: 36 },
  { file: 'pwa-192x192-maskable.png', size: 192, bg: BRAND_COLORS.ground, radius: 0, padding: 24 },
  { file: 'pwa-512x512-maskable.png', size: 512, bg: BRAND_COLORS.ground, radius: 0, padding: 64 },
]

const faviconSvg = renderBrandMarkSvg({ size: 64, bg: null, padding: 0, adaptive: true })
await fs.writeFile(path.join(publicDir, 'favicon.svg'), `${faviconSvg}\n`, 'utf8')
console.log('✓ Generated favicon.svg')

for (const { file, size, bg, radius, padding } of ICONS) {
  const svg = renderBrandMarkSvg({ size, bg, radius, padding })
  const png = await sharp(Buffer.from(svg)).png().toBuffer()
  await fs.writeFile(path.join(publicDir, file), withTextChunk(png, 'impeccable:prompt', PROVENANCE))
  console.log(`✓ Generated ${file} (${size}x${size})`)
}
