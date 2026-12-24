-- Written by Mouse Speed. Delete this file and log in again to undo.
-- Mice to speed up: USB vendor:product, and the time each was unlocked.
local MULTIPLIER = FACTOR
local MICE = {
    -- MICE
}

libinput:register({1})
libinput:connect("new-evdev-device", function(device)
    local info = device:info()
    local id = string.format("%04x:%04x", info.vid or 0, info.pid or 0)
    if not MICE[id] or not device:usages()[evdev.REL_X] then
        return
    end
    libinput:log_info("mouse-speed: " .. MULTIPLIER .. "x on " .. device:name())
    device:connect("evdev-frame", function(_, frame, _)
        for _, v in ipairs(frame) do
            if v.usage == evdev.REL_X or v.usage == evdev.REL_Y then
                v.value = v.value * MULTIPLIER
            end
        end
        return frame
    end)
end)
