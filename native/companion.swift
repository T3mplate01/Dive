// A single local request. Speech must stay on device, even when a locale is missing.
import AVFoundation
import Foundation
import FoundationModels
import Speech

func fail(_ reason: String) -> Never {
    FileHandle.standardError.write(Data((reason + "\n").utf8))
    exit(1)
}

@main
struct Companion {
    @MainActor static func main() async {
        let operation = CommandLine.arguments.last ?? ""
        if operation == "answer" {
            if #available(macOS 26.0, *) {
                guard SystemLanguageModel.default.isAvailable else {
                    fail("Apple Intelligence is unavailable. Check your language, model download and Apple Intelligence settings.")
                }
                let prompt = String(decoding: FileHandle.standardInput.readDataToEndOfFile(), as: UTF8.self)
                do {
                    let session = LanguageModelSession(instructions: "Answer briefly in the user's language. You can only answer in text. You cannot see or change this Mac.")
                    let reply = try await session.respond(to: prompt)
                    print(reply.content)
                } catch { fail("The on-device model could not answer this question.") }
                return
            }
            fail("On-device answers require macOS 26 or newer.")
        }
        guard ["en-US", "nl-NL"].contains(operation),
              let recognizer = SFSpeechRecognizer(locale: Locale(identifier: operation)),
              recognizer.supportsOnDeviceRecognition else {
            fail("On-device speech is unavailable for this language. Try typing or change the language in Details.")
        }
        let permission = await withCheckedContinuation { result in
            SFSpeechRecognizer.requestAuthorization { result.resume(returning: $0) }
        }
        guard permission == .authorized, await AVCaptureDevice.requestAccess(for: .audio) else {
            fail("Allow Speech Recognition and Microphone in System Settings to talk to Dive.")
        }
        let audio = AVAudioEngine()
        let input = audio.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { fail("No microphone is available.") }
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = false
        request.contextualStrings = ["Dive"]
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in request.append(buffer) }
        let recognition = recognizer.recognitionTask(with: request) { result, error in
            if let result, result.isFinal {
                print(result.bestTranscription.formattedString)
                exit(0)
            }
            if error != nil { fail("No on-device transcript. Check the dictation language or try typing.") }
        }
        do { try audio.start() } catch { fail("Could not start the microphone.") }
        try? await Task.sleep(nanoseconds: 6_000_000_000)
        audio.stop()
        input.removeTap(onBus: 0)
        request.endAudio()
        try? await Task.sleep(nanoseconds: 5_000_000_000)
        recognition.cancel()
        fail("No speech detected. Try again.")
    }
}
