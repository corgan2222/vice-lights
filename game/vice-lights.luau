-- Vice Lights: publishes what the lights need. Only reads from the game.
-- Install: copy into the runner's scripts/ folder (the Vice Lights app does that for you).
-- VISE scripts cannot reach lights, so the values go out through vise.storage
-- (scripts/.data/vice-lights.json) and the Vice Lights app reads them from there.
-- A value the game does not give is -1, so one failing native never stops the rest.

local PAUSE_KEY = "F11" -- pauses and resumes the lights; "" for no key

local SAMPLE_SECONDS = 0.1
local HEARTBEAT_SECONDS = 1.0 -- rewrite even if unchanged, so the app knows the game is alive
local NOTICE_SECONDS = 2.5

local CASH, WALLET = 0x7C407083, 0x96F2DE61

local seq = 0
local last_sample = 0
local last_write = 0
local last_body = ""
local announced = false
local paused = vise.storage.get("paused") == true
local notice_until = 0
local now = 0 -- seconds of game ticks, counted here: the same in the game and in tests

local function read(name: string, signature: string, ...: any): number
    local ok, value = pcall(vise.native.call, name, signature, ...)
    if not ok then
        return -1
    end
    if type(value) == "boolean" then
        return if value then 1 else 0
    end
    return if type(value) == "number" then value else -1
end

local function wallet(ped: any): number
    local inventory = read("INVENTORY::_INVENTORY_GET_INVENTORY_ID_FROM_PED", "h->i32", ped)
    if inventory == -1 or inventory == 0 then
        return -1
    end
    return read("INVENTORY::_INVENTORY_GET_ITEM_QUANTITY_IN_PATHSET", "i32,u32,u32->i64", inventory, CASH, WALLET)
end

local function publish(values: { number })
    local parts = table.create(#values)
    for i, value in ipairs(values) do
        parts[i] = string.format("%.0f", value)
    end
    local body = table.concat(parts, "|")
    if body == last_body and now - last_write < HEARTBEAT_SECONDS then
        return
    end
    seq += 1
    local saved, err = pcall(vise.storage.set, "state", string.format("VL1|%d|%s|END", seq, body))
    last_body = body
    last_write = now
    if not announced then
        announced = true
        vise.log(if saved then "vice-lights: publishing, first sample " .. body
            else "vice-lights: storage write failed: " .. tostring(err))
    end
end

vise.on_tick(function(dt: number)
    now += dt
    if PAUSE_KEY ~= "" and vise.input.just_pressed(PAUSE_KEY) then
        paused = not paused
        pcall(vise.storage.set, "paused", paused)
        notice_until = now + NOTICE_SECONDS
        last_body = "" -- the app hears of it at once
        vise.log(if paused then "vice-lights: paused" else "vice-lights: resumed")
    end
    if now - last_sample < SAMPLE_SECONDS then
        return
    end
    last_sample = now
    if not vise.native.available() then
        return
    end
    local ok, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok or not vise.native.handle_valid(ped) then
        return
    end

    local speed, siren, radio = -1, 0, 0
    local in_vehicle = read("PED::IS_PED_IN_ANY_VEHICLE", "h,b,b,b->b", ped, false, false, false)
    if in_vehicle == 1 then
        local ok_v, vehicle = pcall(vise.native.call, "PED::GET_VEHICLE_PED_IS_USING", "h,b->h", ped, false)
        if ok_v and vise.native.handle_valid(vehicle) then
            speed = math.floor(read("ENTITY::GET_ENTITY_SPEED", "h->f32", vehicle) * 3.6 + 0.5) -- m/s to km/h
            siren = read("VEHICLE::IS_VEHICLE_SIREN_ON", "h->b", vehicle)
        end
        radio = read("AUDIO::_GET_PLAYER_RADIO_STATION_HASH", "->u32")
    end

    publish({
        if paused then 1 else 0,
        read("PLAYER::GET_PLAYER_WANTED_LEVEL", "h->i32", ped),
        read("ENTITY::GET_ENTITY_HEALTH", "h->i32", ped),
        read("ENTITY::GET_ENTITY_MAX_HEALTH", "h,b->i32", ped, false),
        read("CLOCK::GET_CLOCK_HOURS", "->i32"),
        read("CLOCK::GET_CLOCK_MINUTES", "->i32"),
        math.floor(read("MISC::GET_RAIN_LEVEL", "->f32") * 100 + 0.5),
        in_vehicle,
        speed,
        siren,
        radio,
        read("PED::IS_PED_SWIMMING", "h->b", ped),
        read("PED::IS_PED_SWIMMING_UNDER_WATER", "h->b", ped),
        read("FIRE::IS_ENTITY_ON_FIRE", "h->b", ped),
        read("PLAYER::IS_SPECIAL_ABILITY_ACTIVE", "h,i32->b", ped, 0),
        read("INTERIOR::GET_INTERIOR_FROM_ENTITY", "h->i32", ped),
        wallet(ped),
    })
end)

if vise.ui and vise.ui.available() then
    vise.ui.on_hud(function()
        if now < notice_until then
            local text = if paused then "Vice Lights paused" else "Vice Lights on"
            vise.ui.draw_rect(24, 24, 190, 30, 16, 12, 22, 200, 6)
            vise.ui.draw_text(36, 31, text, 255, 255, 255, 255)
        end
    end)
end

vise.log("vice-lights: loaded")
