// Sample workspace scripts for a fresh install. Play history starts empty.
import type { ScriptFile } from './store';

export const sampleFiles: ScriptFile[] = [
  {
    id: 'welcome', name: 'welcome.lua', folder: 'workspace',
    content: `-- Welcome to Orion

local Players = game:GetService("Players")
local LocalPlayer = Players.LocalPlayer

print("Hello, " .. LocalPlayer.Name .. "!")
`,
  },
  {
    id: 'fps', name: 'fps_counter.lua', folder: 'workspace',
    content: `-- Prints the average frame rate every five seconds
local RunService = game:GetService("RunService")

local frames, elapsed = 0, 0

RunService.RenderStepped:Connect(function(dt)
    frames += 1
    elapsed += dt
    if elapsed >= 5 then
        print(string.format("%.0f fps", frames / elapsed))
        frames, elapsed = 0, 0
    end
end)
`,
  },
  {
    id: 'hop', name: 'server_hop.lua', folder: 'workspace',
    content: `-- Finds another public server for the current place
local HttpService = game:GetService("HttpService")
local TeleportService = game:GetService("TeleportService")

local url = "https://games.roblox.com/v1/games/" .. game.PlaceId .. "/servers/Public?limit=100"
local ok, body = pcall(function()
    return game:HttpGet(url)
end)
if not ok then
    return warn("Could not load servers:", body)
end

for _, server in ipairs(HttpService:JSONDecode(body).data) do
    if server.id ~= game.JobId and server.playing < server.maxPlayers then
        TeleportService:TeleportToPlaceInstance(game.PlaceId, server.id)
        break
    end
end
`,
  },
  {
    id: 'setup', name: 'global_setup.lua', folder: 'autoexec',
    content: `-- Runs every time a client attaches
print("Global setup loaded")
`,
  },
];
