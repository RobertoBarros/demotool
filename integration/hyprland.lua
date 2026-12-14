hl.layer_rule({
  match = { namespace = "^demotool-(input|canvas)$" },
  no_anim = true,
  animation = "none",
})

local function shortcut(key, id, description)
  hl.bind("Alt_L + " .. key, hl.dsp.global("demotool:" .. id), { description = description })
end

shortcut("Q", "draw", "demotool: apontar e desenhar com o botão esquerdo")
-- Use the physical key to the left of 1, including on layouts with dead keys.
shortcut("code:49", "edit", "demotool: desfazer traço ou segurar para apagar tudo")

-- Native shortcuts release with their main key. End them on left Option release too.
local left_alt = 64 -- XKB keycode for the physical left Alt.
hl.on("input.keyboard.key", function(key, _, state)
  if state == 0 and key == left_alt then
    hl.dispatch(hl.dsp.global("demotool:option-released"))
  end
end)

hl.on("config.unload", function()
  hl.dispatch(hl.dsp.global("demotool:stop"))
end)
