local T = require("vise_test")

local function fake_player()
    T.fake("PLAYER::PLAYER_PED_ID", "h", 1)
    T.fake("PLAYER::GET_PLAYER_WANTED_LEVEL", "i32", 3)
    T.fake("ENTITY::GET_ENTITY_HEALTH", "i32", 150)
    T.fake("ENTITY::GET_ENTITY_MAX_HEALTH", "i32", 200)
    T.fake("CLOCK::GET_CLOCK_HOURS", "i32", 23)
    T.fake("CLOCK::GET_CLOCK_MINUTES", "i32", 5)
end

local function state(): string
    local data = T.storage_read("vice-lights")
    return tostring(data.state)
end

T.test("publishes one record with every value", function()
    fake_player()
    T.wait(400)
    T.logged("vice-lights: publishing")
    local seq, body = string.match(state(), "^VL1|(%d+)|(.+)|END$")
    T.truthy(seq, state())
    local values = string.split(body, "|")
    T.equal(#values, 17)
    T.equal(values[1], "0") -- not paused
    T.equal(values[2], "3") -- wanted
    T.equal(values[3], "150")
    T.equal(values[4], "200")
    T.equal(values[5], "23")
end)

T.test("a value the game does not give is -1", function()
    local values = string.split(string.match(state(), "^VL1|%d+|(.+)|END$"), "|")
    T.equal(values[17], "-1") -- the wallet: no inventory in this test
end)

T.test("the key pauses and resumes, and the app hears of it at once", function()
    T.press("F11")
    T.wait(300)
    T.logged("vice-lights: paused")
    T.equal(string.split(string.match(state(), "^VL1|%d+|(.+)|END$"), "|")[1], "1")
    T.press("F11")
    T.wait(300)
    T.equal(string.split(string.match(state(), "^VL1|%d+|(.+)|END$"), "|")[1], "0")
end)

T.test("the record is rewritten while nothing changes", function()
    local before = tonumber(string.match(state(), "^VL1|(%d+)|"))
    T.wait(2500)
    local after = tonumber(string.match(state(), "^VL1|(%d+)|"))
    T.truthy(after > before, "no heartbeat")
end)
