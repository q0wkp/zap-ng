#!/usr/bin/env node
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
//
// Writes the interface colors that Tabby's "Follow the color scheme" theme gives each of
// Tabby's terminal color schemes, as the reference for the Rust code that derives them
// (app/src/themes/zap_ng_tabby_interface.rs), whose test compares itself with this output.
//
// The color arithmetic is Tabby's: the functions below follow applyThemeVariables,
// ensureContrast and increaseContrast of tabby-core/src/services/themes.service.ts line by
// line, and run on the `color` package of the version Tabby's lock file fixes (4.2.3).
//
// Usage, in an empty directory:
//   npm install color@4.2.3
//   NODE_PATH=node_modules node <REPO>/script/tabby_interface_colors.js \
//     <REPO>/app/resources/tabby_color_schemes/schemes \
//     > <REPO>/app/src/themes/zap_ng_tabby_interface_expected.tsv
//
// Output: one line a scheme, tab-separated: the scheme's name (its file name), then the
// accent and the three surfaces as #rrggbb.

const Color = require('color')
const fs = require('fs')
const path = require('path')

// The least contrast between the accent and the background: WCAG 2.1's 3:1 for the
// graphics of interface components (success criterion 1.4.11).
const ACCENT_CONTRAST = 3
// Colors whose channels differ by no more than this cannot be told apart.
const SAME_COLOR = 4

// A scheme file as Tabby's ColorSchemes provider reads it, with key lines that lack their
// colon read too.
function parseScheme (text) {
    const lines = text.split('\n').map(line => line.trim())
    const variables = {}
    for (const line of lines) {
        if (line.startsWith('#define')) {
            const parts = line.slice('#define'.length).trim().split(/\s+/)
            if (parts.length >= 2) {
                variables[parts[0]] = parts[1]
            }
        }
    }
    const values = {}
    for (const line of lines) {
        if (!line.startsWith('*.')) {
            continue
        }
        const entry = line.slice(2)
        let key, value
        const colon = entry.indexOf(':')
        if (colon >= 0) {
            key = entry.slice(0, colon).trim()
            value = entry.slice(colon + 1).trim()
        } else {
            const match = entry.match(/^(\S+)\s+(.*)$/)
            if (!match) {
                continue
            }
            key = match[1]
            value = match[2].trim()
        }
        values[key] = variables[value] ?? value
    }
    const colors = []
    for (let index = 0; index < 16; index++) {
        colors.push(values[`color${index}`])
    }
    return { foreground: values.foreground, background: values.background, colors }
}

// SPDX-SnippetBegin
// SPDX-SnippetCopyrightText: Copyright (c) 2017 Tabby Developers
// SPDX-License-Identifier: MIT
function increaseContrast (color, against, minimum, step) {
    color = color.hsl()
    let lightness = Math.max(color.lightness(), 0.01)
    color = color.lightness(lightness)
    while (
        (step < 1 && lightness > 1 ||
         step > 1 && lightness < 99) &&
         color.contrast(against) < minimum) {
        lightness *= step
        color = color.lightness(lightness)
    }
    return color
}

function ensureContrast (color, against, minimum) {
    const a = increaseContrast(color, against, minimum, 1.1)
    const b = increaseContrast(color, against, minimum, 0.9)
    return a.contrast(against) > b.contrast(against) ? a : b
}
// SPDX-SnippetEnd

function distance (a, b) {
    const x = Color(a).rgb().round().array()
    const y = Color(b).rgb().round().array()
    return Math.max(...x.map((channel, index) => Math.abs(channel - y[index])))
}

function interfaceColors (theme) {
    // SPDX-SnippetBegin
    // SPDX-SnippetCopyrightText: Copyright (c) 2017 Tabby Developers
    // SPDX-License-Identifier: MIT
    const isDark = Color(theme.background).luminosity() < Color(theme.foreground).luminosity()
    const more = (some, factor) => isDark ? Color(some).darken(factor) : Color(some).lighten(factor)
    const less = (some, factor) => !isDark ? Color(some).darken(factor) : Color(some).lighten(factor)
    const mix = weight => Color(theme.background).mix(Color(theme.foreground), weight).string()

    // Tabby's variables.
    const backgroundMore = more(Color(theme.background).string(), 0.25).string()
    const backgroundMore2 = more(backgroundMore, 0.25).string()
    const backgroundLess = mix(0.04)
    const backgroundLess2 = mix(0.08)
    const primary = theme.colors[4]
    const secondary = isDark
        ? less(theme.background, 0.5).string()
        : less(theme.background, 0.125).string()
    // SPDX-SnippetEnd

    // What ZapNG takes of them.
    let accent = Color(primary)
    if (accent.contrast(Color(theme.background)) < ACCENT_CONTRAST) {
        accent = ensureContrast(accent.hsl(), Color(theme.background).hsl(), ACCENT_CONTRAST)
    }
    const flat = distance(theme.background, backgroundMore2) <= SAME_COLOR
    const surface1 = flat ? backgroundLess : backgroundMore
    const surface2 = flat ? backgroundLess2 : backgroundMore2
    const surface3 = distance(theme.background, secondary) <= SAME_COLOR ? mix(0.12) : secondary

    return [accent.string(), surface1, surface2, surface3]
        .map(color => Color(color).hex().toLowerCase())
}

const directory = process.argv[2]
for (const name of fs.readdirSync(directory).sort()) {
    const theme = parseScheme(fs.readFileSync(path.join(directory, name), 'utf8'))
    if (!theme.background || !theme.foreground || theme.colors.some(color => !color)) {
        process.stderr.write(`not read: ${name}\n`)
        continue
    }
    process.stdout.write([name, ...interfaceColors(theme)].join('\t') + '\n')
}
