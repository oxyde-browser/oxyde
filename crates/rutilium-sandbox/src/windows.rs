//! Bac à sable sous Windows : jeton restreint, niveau d'intégrité bas, objet
//! de travail, politiques d'atténuation.
//!
//! Tout le code `unsafe` du crate est ici. Chaque appel au système est
//! enveloppé au plus près, et les poignées vivent dans des [`OwnedHandle`] :
//! aucune n'est fermée deux fois ni oubliée, quel que soit le chemin de
//! sortie.

#![allow(unsafe_code, reason = "appels à l'API Win32, sans équivalent sûr")]

use std::ffi::c_void;
use std::io::{self, PipeReader, PipeWriter};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use crate::Policy;

use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, GENERIC_ALL, GetLastError, HANDLE, HANDLE_FLAG_INHERIT,
    SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::{
    ACL, ACL_REVISION, AddAccessAllowedAce, CreateRestrictedToken, CreateWellKnownSid,
    DISABLE_MAX_PRIVILEGE, DuplicateTokenEx, GetLengthSid, GetTokenInformation, InitializeAcl,
    InitializeSecurityDescriptor, RevertToSelf, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR,
    SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES, SecurityImpersonation, SetSecurityDescriptorDacl,
    SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DEFAULT_DACL,
    TOKEN_DUPLICATE, TOKEN_GROUPS, TOKEN_IMPERSONATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TOKEN_USER, TokenDefaultDacl, TokenGroups, TokenImpersonation, TokenIntegrityLevel, TokenUser,
    WELL_KNOWN_SID_TYPE, WinBuiltinUsersSid, WinLocalSystemSid, WinLowLabelSid,
    WinRestrictedCodeSid, WinWorldSid,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Registry::RegDisablePredefinedCacheEx;
use windows_sys::Win32::System::SystemServices::SECURITY_DESCRIPTOR_REVISION;
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessAsUserW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess, INFINITE,
    InitializeProcThreadAttributeList, OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROCESS_INFORMATION, ProcessChildProcessPolicy, ProcessDynamicCodePolicy,
    ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, SetProcessMitigationPolicy, SetThreadToken, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

/// Attribut d'un groupe de jeton : identifiant de la session d'ouverture.
const SE_GROUP_LOGON_ID: u32 = 0xC000_0000;
/// Attribut d'un groupe de jeton : étiquette d'intégrité.
const SE_GROUP_INTEGRITY: u32 = 0x20;

/// Erreur du dernier appel système, précédée de ce qu'on tentait.
fn last_error(what: &str) -> io::Error {
    let error = io::Error::last_os_error();
    io::Error::new(error.kind(), format!("{what} : {error}"))
}

/// Prend possession d'une poignée que le système vient de rendre.
///
/// # Safety
///
/// `handle` doit être une poignée ouverte, valide, que personne d'autre ne
/// fermera.
unsafe fn own(handle: HANDLE) -> OwnedHandle {
    // SAFETY: garanti par l'appelant.
    unsafe { OwnedHandle::from_raw_handle(handle) }
}

/// Identifiant de sécurité, dans un tampon aligné comme l'exige le système.
#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct Sid([u8; SECURITY_MAX_SID_SIZE as usize]);

impl Sid {
    fn as_ptr(&self) -> *mut c_void {
        self.0.as_ptr().cast_mut().cast()
    }

    fn well_known(kind: WELL_KNOWN_SID_TYPE) -> io::Result<Self> {
        let mut sid = Self([0; SECURITY_MAX_SID_SIZE as usize]);
        let mut size = SECURITY_MAX_SID_SIZE;
        // SAFETY: `sid` est un tampon de `size` octets, accessible en
        // écriture et aligné ; le système n'y écrit pas au-delà de `size`.
        let ok = unsafe {
            CreateWellKnownSid(kind, null_mut(), sid.0.as_mut_ptr().cast(), &raw mut size)
        };
        if ok == 0 {
            return Err(last_error("security identifier unavailable"));
        }
        Ok(sid)
    }
}

/// Jeton du processus courant, avec les droits qu'il faut pour en tirer un
/// jeton restreint.
fn process_token() -> io::Result<OwnedHandle> {
    let mut token: HANDLE = null_mut();
    let access = TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT;
    // SAFETY: sans condition préalable ; rend une pseudo-poignée toujours valide.
    let current = unsafe { GetCurrentProcess() };
    // SAFETY: `current` est valide ; `token` reçoit une poignée que nous
    // prenons en charge juste après.
    let ok = unsafe { OpenProcessToken(current, access, &raw mut token) };
    if ok == 0 {
        return Err(last_error("process token inaccessible"));
    }
    // SAFETY: l'appel a réussi : `token` est une poignée neuve, à nous.
    Ok(unsafe { own(token) })
}

/// Groups of `token`, with their attributes.
fn token_groups(token: &OwnedHandle) -> io::Result<Vec<(Sid, u32)>> {
    let mut needed = 0u32;
    // SAFETY: tampon nul de longueur nulle : l'appel ne fait que rendre la
    // taille nécessaire dans `needed`.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenGroups,
            null_mut(),
            0,
            &raw mut needed,
        );
    }
    // SAFETY: lecture du code d'erreur du fil courant.
    if needed == 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return Err(last_error("token groups unreadable"));
    }
    let bytes = needed as usize;
    // Tampon de `u64` : aligné pour `TOKEN_GROUPS`, qui contient des pointeurs.
    let mut buffer = vec![0u64; bytes.div_ceil(size_of::<u64>())];
    // SAFETY: `buffer` fait au moins `needed` octets, accessibles en écriture.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenGroups,
            buffer.as_mut_ptr().cast(),
            needed,
            &raw mut needed,
        )
    };
    if ok == 0 {
        return Err(last_error("token groups unreadable"));
    }
    let groups = buffer.as_ptr().cast::<TOKEN_GROUPS>();
    // SAFETY: l'appel a réussi : le tampon commence par un `TOKEN_GROUPS`
    // valide, et il est aligné sur 8 octets.
    let count = unsafe { (*groups).GroupCount } as usize;
    // Le tableau annoncé doit tenir dans le tampon que nous avons fourni.
    let first = std::mem::offset_of!(TOKEN_GROUPS, Groups);
    let fits = count
        .checked_mul(size_of::<SID_AND_ATTRIBUTES>())
        .and_then(|array| array.checked_add(first))
        .is_some_and(|end| end <= buffer.len() * size_of::<u64>());
    if !fits {
        return Err(io::Error::other("token groups inconsistent"));
    }
    // SAFETY: le tampon commence par un `TOKEN_GROUPS` valide : l'adresse de
    // son champ `Groups` se calcule sans rien lire.
    let first_entry = unsafe { &raw const (*groups).Groups }.cast::<SID_AND_ATTRIBUTES>();
    // SAFETY: `count` éléments tiennent dans le tampon (vérifié ci-dessus),
    // et le système les a initialisés.
    let entries = unsafe { std::slice::from_raw_parts(first_entry, count) };
    let mut found = Vec::with_capacity(count);
    for entry in entries {
        if entry.Sid.is_null() {
            continue;
        }
        // SAFETY: `entry.Sid` désigne un identifiant valide, rendu par le
        // système dans le tampon encore vivant.
        let len = unsafe { GetLengthSid(entry.Sid) } as usize;
        let mut sid = Sid([0; SECURITY_MAX_SID_SIZE as usize]);
        if len == 0 || len > sid.0.len() {
            continue;
        }
        // SAFETY: `len` octets lisibles à la source (longueur donnée par le
        // système) et inscriptibles à la destination (vérifié ci-dessus) ;
        // les deux zones sont distinctes.
        unsafe { std::ptr::copy_nonoverlapping(entry.Sid.cast::<u8>(), sid.0.as_mut_ptr(), len) };
        found.push((sid, entry.Attributes));
    }
    Ok(found)
}

/// Identifiant de la session d'ouverture de `token` : il donne accès au
/// bureau et à la station de fenêtres, pas aux fichiers de l'utilisateur.
fn logon_sid(token: &OwnedHandle) -> io::Result<Option<Sid>> {
    Ok(token_groups(token)?
        .into_iter()
        .find(|(_, attributes)| attributes & SE_GROUP_LOGON_ID == SE_GROUP_LOGON_ID)
        .map(|(sid, _)| sid))
}

/// Identifier of the user of `token`.
fn user_sid(token: &OwnedHandle) -> io::Result<Sid> {
    // `u64`: aligned for `TOKEN_USER`, and larger than it and its identifier.
    let mut buffer = [0u64; 32];
    let mut size = 0u32;
    let room = u32::try_from(size_of_val(&buffer)).map_err(io::Error::other)?;
    // SAFETY: `buffer` is `room` writable bytes.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            room,
            &raw mut size,
        )
    };
    if ok == 0 {
        return Err(last_error("token user unreadable"));
    }
    // SAFETY: the call succeeded: the buffer starts with a valid
    // `TOKEN_USER`, and is aligned for it.
    let source = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    // SAFETY: `source` is a valid identifier, in the buffer still alive.
    let len = unsafe { GetLengthSid(source) } as usize;
    let mut sid = Sid([0; SECURITY_MAX_SID_SIZE as usize]);
    if len == 0 || len > sid.0.len() {
        return Err(io::Error::other("token user inconsistent"));
    }
    // SAFETY: `len` bytes are readable at the source and writable at the
    // destination (checked above); the two areas are distinct.
    unsafe { std::ptr::copy_nonoverlapping(source.cast::<u8>(), sid.0.as_mut_ptr(), len) };
    Ok(sid)
}

/// Access of a token given to a child.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    /// What [`Policy::Locked`] leaves for good.
    Locked,
    /// What [`Policy::Networked`] leaves for good.
    Networked,
    /// What a locked process starts with, until [`harden`]: restricted, but
    /// to every identifier of the user, so to nothing less than
    /// `Networked`. It must be a restricted token: the system does not let
    /// a process whose token is restricted take on one that is not.
    Starting,
}

/// Jeton pour le processus de rendu, tiré de celui du navigateur :
///
/// - tous les privilèges retirés ;
/// - accès restreint aux objets ouverts à tout le monde, aux utilisateurs
///   ou à la session, donc ni aux fichiers du profil de l'utilisateur, ni à
///   son registre;
/// - the process, its threads and what it creates are open to the user and to
///   the system only: see [`close_to_session`];
/// - niveau d'intégrité bas : aucune écriture vers ce que l'utilisateur
///   peut modifier.
///
/// Avec [`Policy::Networked`], l'accès n'est pas restreint par identifiants :
/// la résolution de noms et les connexions passent par des services du
/// système qui refusent un jeton ainsi restreint.
fn restricted_token(access: Access) -> io::Result<OwnedHandle> {
    let token = process_token()?;
    let mut sids = Vec::new();
    if access == Access::Starting {
        sids.push(user_sid(&token)?);
        sids.push(Sid::well_known(WinRestrictedCodeSid)?);
        sids.extend(
            token_groups(&token)?
                .into_iter()
                .filter(|(_, attributes)| attributes & SE_GROUP_INTEGRITY == 0)
                .map(|(sid, _)| sid),
        );
    }
    if access == Access::Locked {
        // Not `WinRestrictedCodeSid`: Windows opens the registry of the user
        // to it, for reading.
        sids.extend([
            Sid::well_known(WinBuiltinUsersSid)?,
            Sid::well_known(WinWorldSid)?,
        ]);
        #[cfg(test)]
        if tests::RESTRICTED_CODE.get() {
            sids.push(Sid::well_known(WinRestrictedCodeSid)?);
        }
        if let Some(logon) = logon_sid(&token)? {
            sids.push(logon);
        }
    }
    let restricting: Vec<SID_AND_ATTRIBUTES> = sids
        .iter()
        .map(|sid| SID_AND_ATTRIBUTES {
            Sid: sid.as_ptr(),
            Attributes: 0,
        })
        .collect();
    let count = u32::try_from(restricting.len()).map_err(io::Error::other)?;
    let mut restricted: HANDLE = null_mut();
    // SAFETY: `token` est ouvert ; `restricting` désigne `count` entrées
    // dont les identifiants (`sids`) vivent jusqu'à la fin de la fonction ;
    // `restricted` reçoit une poignée prise en charge juste après.
    let ok = unsafe {
        CreateRestrictedToken(
            token.as_raw_handle(),
            DISABLE_MAX_PRIVILEGE,
            0,
            null(),
            0,
            null(),
            count,
            if restricting.is_empty() {
                null()
            } else {
                restricting.as_ptr()
            },
            &raw mut restricted,
        )
    };
    if ok == 0 {
        return Err(last_error("restricted token cannot be created"));
    }
    // SAFETY: l'appel a réussi : `restricted` est une poignée neuve, à nous.
    let restricted = unsafe { own(restricted) };

    let low = Sid::well_known(WinLowLabelSid)?;
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: low.as_ptr(),
            Attributes: SE_GROUP_INTEGRITY,
        },
    };
    // SAFETY: `low` est un identifiant valide, vivant pour la durée de l'appel.
    let sid_len = unsafe { GetLengthSid(low.as_ptr()) };
    let size = u32::try_from(size_of::<TOKEN_MANDATORY_LABEL>())
        .map_err(io::Error::other)?
        .saturating_add(sid_len);
    // SAFETY: `label` est une structure valide de la taille annoncée, qui
    // désigne `low`, vivant ; le jeton a été ouvert avec le droit de
    // modifier son étiquette.
    let ok = unsafe {
        SetTokenInformation(
            restricted.as_raw_handle(),
            TokenIntegrityLevel,
            (&raw const label).cast(),
            size,
        )
    };
    if ok == 0 {
        return Err(last_error("integrity level cannot be lowered"));
    }
    #[cfg(test)]
    if tests::OPEN_TO_SESSION.get() {
        return Ok(restricted);
    }
    close_to_session(&restricted)?;
    Ok(restricted)
}

/// Access list that opens an object to a few identifiers only.
struct AccessList {
    /// An access list is aligned on four bytes. Large enough for its header
    /// and two entries with the longest identifier.
    storage: [u32; 64],
}

impl AccessList {
    fn new(entries: &[(&Sid, u32)]) -> io::Result<Self> {
        let mut list = Self { storage: [0; 64] };
        let room = u32::try_from(size_of_val(&list.storage)).map_err(io::Error::other)?;
        let target = list.storage.as_mut_ptr().cast();
        // SAFETY: `target` is `room` writable, aligned bytes.
        if unsafe { InitializeAcl(target, room, ACL_REVISION) } == 0 {
            return Err(last_error("access list cannot be created"));
        }
        for (sid, access) in entries {
            // SAFETY: the list was initialized above, and says itself how much
            // room it has; `sid` is a valid identifier.
            let ok = unsafe { AddAccessAllowedAce(target, ACL_REVISION, *access, sid.as_ptr()) };
            if ok == 0 {
                return Err(last_error("access list cannot be filled"));
            }
        }
        Ok(list)
    }

    fn as_ptr(&self) -> *const ACL {
        self.storage.as_ptr().cast()
    }
}

/// Changes the access list that `token` gives to the process started with it,
/// to its threads and to what it creates: the user and the system only.
///
/// The one the system prepares also lets the logon session read them. A
/// locked token holds the session: a renderer could read the memory of the
/// others, and that of the network process, with its cookies.
fn close_to_session(token: &OwnedHandle) -> io::Result<()> {
    let user = user_sid(token)?;
    let system = Sid::well_known(WinLocalSystemSid)?;
    let list = AccessList::new(&[(&user, GENERIC_ALL), (&system, GENERIC_ALL)])?;
    let default = TOKEN_DEFAULT_DACL {
        DefaultDacl: list.as_ptr().cast_mut(),
    };
    let size = u32::try_from(size_of::<TOKEN_DEFAULT_DACL>()).map_err(io::Error::other)?;
    // SAFETY: `default` is a valid structure, which points to `list`, alive;
    // the system reads the list where the pointer leads.
    let ok = unsafe {
        SetTokenInformation(
            token.as_raw_handle(),
            TokenDefaultDacl,
            (&raw const default).cast(),
            size,
        )
    };
    if ok == 0 {
        return Err(last_error("default access list refused"));
    }
    Ok(())
}

/// Token the main thread of a locked process starts with. The libraries it
/// is linked to initialize before its first instruction, and those of the
/// windows (`user32`) must open the desktop: where the locked token cannot,
/// the system ends the process there (`0xC0000142`).
///
/// No other process may take it: by default the system lets the session open
/// the tokens of its processes, and a locked token holds the session. Only
/// the user may query this one, which the libraries do as they initialize;
/// a locked token does not hold the user.
fn starting_token() -> io::Result<OwnedHandle> {
    let primary = restricted_token(Access::Starting)?;
    let user = user_sid(&primary)?;
    let list = AccessList::new(&[(&user, TOKEN_QUERY)])?;
    // SAFETY: structure of integers and pointers: zero is a valid value.
    let mut descriptor: SECURITY_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let target = (&raw mut descriptor).cast();
    // SAFETY: `target` is a writable security descriptor.
    if unsafe { InitializeSecurityDescriptor(target, SECURITY_DESCRIPTOR_REVISION) } == 0 {
        return Err(last_error("security descriptor cannot be created"));
    }
    // SAFETY: the descriptor was initialized above; it points to `list`,
    // which lives to the end of the function.
    if unsafe { SetSecurityDescriptorDacl(target, 1, list.as_ptr(), 0) } == 0 {
        return Err(last_error("access list refused"));
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).map_err(io::Error::other)?,
        lpSecurityDescriptor: target,
        bInheritHandle: 0,
    };
    let attributes = &raw const attributes;
    #[cfg(test)]
    let attributes = if tests::DEFAULT_ACCESS_LIST.get() {
        null()
    } else {
        attributes
    };
    let mut token: HANDLE = null_mut();
    // SAFETY: `primary` is open; `attributes` and all it points to are alive;
    // `token` receives a handle taken in charge right after.
    let ok = unsafe {
        DuplicateTokenEx(
            primary.as_raw_handle(),
            TOKEN_IMPERSONATE | TOKEN_QUERY,
            attributes,
            SecurityImpersonation,
            TokenImpersonation,
            &raw mut token,
        )
    };
    if ok == 0 {
        return Err(last_error("starting token cannot be created"));
    }
    // SAFETY: the call succeeded: `token` is a new handle, ours.
    Ok(unsafe { own(token) })
}

/// Objet de travail du processus de rendu : il meurt avec le navigateur, ne
/// lance aucun processus, et n'a accès ni au presse-papiers, ni aux réglages
/// du système, ni aux fenêtres des autres.
fn job() -> io::Result<OwnedHandle> {
    // SAFETY: objet anonyme, attributs de sécurité par défaut.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err(last_error("job object cannot be created"));
    }
    // SAFETY: l'appel a réussi : `job` est une poignée neuve, à nous.
    let job = unsafe { own(job) };

    // SAFETY: structure faite d'entiers et de pointeurs : la valeur nulle
    // en est une valeur valide.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
        .map_err(io::Error::other)?;
    // SAFETY: `limits` est une structure valide de la taille annoncée.
    let ok = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size,
        )
    };
    if ok == 0 {
        return Err(last_error("job object limits refused"));
    }

    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    let size =
        u32::try_from(size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>()).map_err(io::Error::other)?;
    // SAFETY: `ui` est une structure valide de la taille annoncée.
    let ok = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicUIRestrictions,
            (&raw const ui).cast(),
            size,
        )
    };
    if ok == 0 {
        return Err(last_error("user interface restrictions refused"));
    }
    Ok(job)
}

/// Rend `handle` héritable par un processus enfant.
fn make_inheritable(handle: &impl AsHandle) -> io::Result<()> {
    let raw = handle.as_handle().as_raw_handle();
    // SAFETY: `raw` est une poignée ouverte, empruntée pour la durée de l'appel.
    let ok = unsafe { SetHandleInformation(raw, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    if ok == 0 {
        return Err(last_error("handle cannot be passed on"));
    }
    Ok(())
}

/// Liste d'attributs de création de processus : elle borne les poignées dont
/// l'enfant hérite à celles qu'on lui destine.
struct AttributeList {
    /// Mémoire de la liste, alignée sur 8 octets.
    storage: Vec<u64>,
    /// Poignées désignées par la liste : elles doivent vivre aussi longtemps
    /// qu'elle.
    _handles: Box<[HANDLE]>,
}

impl AttributeList {
    fn with_handles(handles: Vec<HANDLE>) -> io::Result<Self> {
        let handles = handles.into_boxed_slice();
        let mut size = 0usize;
        // SAFETY: liste nulle : l'appel ne fait que rendre la taille
        // nécessaire dans `size`.
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &raw mut size) };
        if size == 0 {
            return Err(last_error("attribute list cannot be sized"));
        }
        let mut storage = vec![0u64; size.div_ceil(size_of::<u64>())];
        // SAFETY: `storage` fait au moins `size` octets, accessibles en écriture.
        let ok = unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 1, 0, &raw mut size)
        };
        if ok == 0 {
            return Err(last_error("attribute list cannot be created"));
        }
        let list = Self {
            storage,
            _handles: handles,
        };
        // SAFETY: la liste est initialisée ; la valeur désigne le tableau de
        // poignées, de la taille annoncée, que la liste garde en vie.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                list.storage.as_ptr().cast_mut().cast(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                list._handles.as_ptr().cast(),
                std::mem::size_of_val(&*list._handles),
                null_mut(),
                null(),
            )
        };
        if ok == 0 {
            return Err(last_error("handles of the child refused"));
        }
        Ok(list)
    }

    fn as_ptr(&self) -> *mut c_void {
        self.storage.as_ptr().cast_mut().cast()
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: la liste a été initialisée par `with_handles` et n'est
        // détruite qu'ici.
        unsafe { DeleteProcThreadAttributeList(self.as_ptr()) };
    }
}

/// Processus lancé dans le bac à sable.
#[derive(Debug)]
pub(crate) struct Restricted {
    process: OwnedHandle,
    /// Gardé ouvert : sa fermeture tue le processus.
    _job: OwnedHandle,
    /// Identifier of the main thread.
    #[cfg(test)]
    main_thread: u32,
}

impl Restricted {
    pub(crate) fn kill(&mut self) {
        // SAFETY: `process` est une poignée ouverte sur le processus. Un
        // échec (processus déjà terminé) est sans conséquence.
        unsafe { TerminateProcess(self.process.as_raw_handle(), 1) };
    }

    /// Identifier of the process.
    #[cfg(test)]
    fn id(&self) -> u32 {
        // SAFETY: `process` is an open handle on the process.
        unsafe { windows_sys::Win32::System::Threading::GetProcessId(self.process.as_raw_handle()) }
    }

    pub(crate) fn wait(&mut self) {
        // SAFETY: `process` est une poignée ouverte sur le processus.
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), INFINITE) };
    }

    /// Exit code of the process, `None` while it runs.
    pub(crate) fn exit_code(&self) -> Option<u32> {
        // SAFETY: `process` is an open handle on the process; a zero delay
        // only reads its state.
        let state = unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) };
        if state != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: the handle is open, with every right on the process, and
        // `code` is writable.
        let ok = unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &raw mut code) };
        (ok != 0).then_some(code)
    }
}

/// Ligne de commande : chaque argument entre guillemets, suivant les règles
/// de découpage de la bibliothèque C de Microsoft.
fn command_line(executable: &Path, arguments: &[&str]) -> io::Result<Vec<u16>> {
    let mut line: Vec<u16> = Vec::new();
    let mut push = |argument: &[u16]| -> io::Result<()> {
        if argument.contains(&0) {
            return Err(io::Error::other("argument containing a null character"));
        }
        if !line.is_empty() {
            line.push(u16::from(b' '));
        }
        line.push(u16::from(b'"'));
        let mut backslashes = 0usize;
        for unit in argument {
            if *unit == u16::from(b'\\') {
                backslashes += 1;
            } else {
                if *unit == u16::from(b'"') {
                    // Les barres obliques inverses qui précèdent un
                    // guillemet sont doublées, et le guillemet échappé.
                    line.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes + 1));
                }
                backslashes = 0;
            }
            line.push(*unit);
        }
        // Celles qui précèdent le guillemet fermant sont doublées.
        line.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
        line.push(u16::from(b'"'));
        Ok(())
    };
    push(&executable.as_os_str().encode_wide().collect::<Vec<_>>())?;
    for argument in arguments {
        push(&argument.encode_utf16().collect::<Vec<_>>())?;
    }
    line.push(0);
    Ok(line)
}

/// Lance `executable` dans le bac à sable, relié par deux tubes : ce que le
/// parent écrit arrive sur l'entrée standard de l'enfant, et il lit sa
/// sortie standard.
pub(crate) fn spawn(
    executable: &Path,
    arguments: &[&str],
    policy: Policy,
) -> io::Result<(Restricted, PipeWriter, PipeReader)> {
    let token = restricted_token(match policy {
        Policy::Locked => Access::Locked,
        Policy::Networked => Access::Networked,
    })?;
    let starting = match policy {
        #[cfg(test)]
        Policy::Locked if tests::NO_STARTING_TOKEN.get() => None,
        Policy::Locked => Some(starting_token()?),
        Policy::Networked => None,
    };
    let job = job()?;
    let (child_stdin, to_child) = io::pipe()?;
    let (from_child, child_stdout) = io::pipe()?;
    make_inheritable(&child_stdin)?;
    make_inheritable(&child_stdout)?;
    // La sortie d'erreur du parent, pour le journal de l'enfant ; il s'en
    // passe si elle n'existe pas (application sans console).
    let child_stderr = io::stderr()
        .as_handle()
        .try_clone_to_owned()
        .ok()
        .filter(|handle| make_inheritable(handle).is_ok());

    let mut inherited = vec![child_stdin.as_raw_handle(), child_stdout.as_raw_handle()];
    if let Some(stderr) = &child_stderr {
        inherited.push(stderr.as_raw_handle());
    }
    let attributes = AttributeList::with_handles(inherited)?;

    let application: Vec<u16> = executable
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    if application[..application.len() - 1].contains(&0) {
        return Err(io::Error::other("path containing a null character"));
    }
    let mut line = command_line(executable, arguments)?;

    // SAFETY: structure faite d'entiers et de pointeurs : la valeur nulle
    // en est une valeur valide.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb =
        u32::try_from(size_of::<STARTUPINFOEXW>()).map_err(io::Error::other)?;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = child_stdin.as_raw_handle();
    startup.StartupInfo.hStdOutput = child_stdout.as_raw_handle();
    startup.StartupInfo.hStdError = child_stderr
        .as_ref()
        .map_or(null_mut(), AsRawHandle::as_raw_handle);
    startup.lpAttributeList = attributes.as_ptr();

    #[cfg(test)]
    let mut desktop = tests::DESKTOP.take();
    #[cfg(test)]
    if let Some(name) = &mut desktop {
        startup.StartupInfo.lpDesktop = name.as_mut_ptr();
    }

    // SAFETY: structure de sortie faite d'entiers et de pointeurs.
    let mut information: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `token` est un jeton primaire restreint tiré du nôtre ;
    // `application` et `line` sont des chaînes UTF-16 terminées par un zéro,
    // `line` étant modifiable comme l'exige l'appel ; `startup` est une
    // `STARTUPINFOEXW` complète dont la liste d'attributs et les poignées
    // vivent jusqu'à la fin de la fonction ; `information` reçoit deux
    // poignées prises en charge juste après. L'enfant naît suspendu.
    let ok = unsafe {
        CreateProcessAsUserW(
            token.as_raw_handle(),
            application.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED,
            null(),
            null(),
            (&raw const startup).cast(),
            &raw mut information,
        )
    };
    if ok == 0 {
        return Err(last_error("cannot launch in the sandbox"));
    }
    // SAFETY: l'appel a réussi : la poignée du processus est neuve, à nous.
    let process = unsafe { own(information.hProcess) };
    // SAFETY: de même pour celle de son fil principal.
    let thread = unsafe { own(information.hThread) };
    let mut child = Restricted {
        process,
        _job: job,
        #[cfg(test)]
        main_thread: information.dwThreadId,
    };

    // L'enfant est encore suspendu : il n'exécute rien avant d'être dans
    // son objet de travail.
    // SAFETY: les deux poignées sont ouvertes.
    let assigned = unsafe {
        AssignProcessToJobObject(child._job.as_raw_handle(), child.process.as_raw_handle())
    };
    if assigned == 0 {
        let error = last_error("job object refused by the process");
        child.kill();
        return Err(error);
    }
    if let Some(starting) = &starting {
        let target = thread.as_raw_handle();
        // SAFETY: `target` is the open handle of the suspended main thread,
        // and `starting` an open impersonation token.
        let ok = unsafe { SetThreadToken(&raw const target, starting.as_raw_handle()) };
        if ok == 0 {
            let error = last_error("starting token refused");
            child.kill();
            return Err(error);
        }
    }
    // SAFETY: `thread` est le fil principal, suspendu, du processus enfant.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        let error = last_error("cannot start the process");
        child.kill();
        return Err(error);
    }
    // Les extrémités de l'enfant se ferment ici : s'il s'arrête, le parent
    // voit la fin du tube.
    Ok((child, to_child, from_child))
}

/// Durcit le processus courant : à appeler par le processus de rendu avant
/// de traiter le moindre contenu.
///
/// - the wider access the main thread started with is given up, with the
///   registry of the user that a library may have opened with it;
/// - pas de code produit à l'exécution (le moteur JavaScript est un
///   interpréteur) ;
/// - pas de points d'extension du système (bibliothèques injectées par des
///   crochets) ;
/// - pas de bibliothèque chargée depuis un partage réseau ;
/// - pas de processus enfant.
///
/// Renvoie le nom des politiques que le système a refusées.
pub(crate) fn harden() -> Vec<&'static str> {
    // SAFETY: no precondition; without effect on a thread that has no token
    // of its own.
    if unsafe { RevertToSelf() } == 0 {
        // Going on would run the content of the web with that access.
        eprintln!("sandbox: {}", last_error("starting token kept"));
        std::process::abort();
    }
    // `advapi32` keeps the registry of the user open once a library has used
    // it, here with that access: this closes it, and keeps it closed.
    // SAFETY: no precondition.
    let status = unsafe { RegDisablePredefinedCacheEx() };
    if status != 0 {
        eprintln!("sandbox: registry of the user kept open: error {status}");
        std::process::abort();
    }
    let policies = [
        (ProcessDynamicCodePolicy, 1u32, "dynamic code"),
        (ProcessExtensionPointDisablePolicy, 1, "extension points"),
        (ProcessImageLoadPolicy, 1, "remote images"),
        (ProcessChildProcessPolicy, 1, "child processes"),
    ];
    let mut refused = Vec::new();
    for (policy, flags, name) in policies {
        // SAFETY: chacune de ces politiques se décrit par une structure
        // d'un seul champ de 32 bits ; `flags` en est une valeur valide, de
        // la taille annoncée.
        let ok = unsafe {
            SetProcessMitigationPolicy(policy, (&raw const flags).cast(), size_of::<u32>())
        };
        if ok == 0 {
            refused.push(name);
        }
    }
    refused
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::Read;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_ALL_ACCESS, KEY_READ, REG_OPTION_VOLATILE, RegCloseKey,
        RegCreateKeyExW, RegDeleteKeyW, RegOpenKeyExW,
    };
    use windows_sys::Win32::System::StationsAndDesktops::CreateDesktopW;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenThread, OpenThreadToken, PROCESS_DUP_HANDLE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
        THREAD_QUERY_LIMITED_INFORMATION,
    };

    thread_local! {
        /// Name of the desktop the next process is given.
        pub(super) static DESKTOP: Cell<Option<Vec<u16>>> = const { Cell::new(None) };
        /// Starts a locked process without its starting token.
        pub(super) static NO_STARTING_TOKEN: Cell<bool> = const { Cell::new(false) };
        /// Restricts a locked token to `RESTRICTED` too.
        pub(crate) static RESTRICTED_CODE: Cell<bool> = const { Cell::new(false) };
        /// Leaves a process open to the logon session, as the system does.
        pub(super) static OPEN_TO_SESSION: Cell<bool> = const { Cell::new(false) };
        /// Leaves the starting token the access list the system gives it.
        pub(super) static DEFAULT_ACCESS_LIST: Cell<bool> = const { Cell::new(false) };
    }

    /// Runs the probes before `main`: the starting token is that of the main
    /// thread, where the test harness runs nothing.
    #[used]
    #[unsafe(link_section = ".CRT$XCU")]
    static PROBES: extern "C" fn() = run_probe;

    extern "C" fn run_probe() {
        let mut arguments = std::env::args().skip(1);
        if arguments.next().as_deref() != Some("--sonde") {
            return;
        }
        match arguments.next().as_deref() {
            Some("confinement") => crate::tests::probe(),
            Some("attente") => {
                let _ = io::stdin().read_to_end(&mut Vec::new());
            }
            Some("memoire") => {
                let process = arguments.next().and_then(|id| id.parse().ok());
                probe_process(process.expect("process"));
            }
            Some("jeton") => {
                let thread = arguments.next().and_then(|id| id.parse().ok());
                probe_token(thread.expect("thread"));
            }
            _ => std::process::exit(2),
        }
        std::process::exit(0);
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Security descriptor described by `rules`, never freed.
    fn descriptor(rules: &str) -> SECURITY_ATTRIBUTES {
        let rules = wide(rules);
        let mut descriptor = null_mut();
        // SAFETY: `rules` ends with a zero; `descriptor` receives a block
        // that this test leaves to the end of its process.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                rules.as_ptr(),
                SDDL_REVISION_1,
                &raw mut descriptor,
                null_mut(),
            )
        };
        assert_ne!(ok, 0, "{}", last_error("security descriptor"));
        SECURITY_ATTRIBUTES {
            nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).expect("size"),
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        }
    }

    /// Key of the user's registry open as Windows opens the others: to the
    /// user, and to restricted tokens for reading.
    const USER_KEY: &str = "Rutilium-sandbox-test";

    /// Creates [`USER_KEY`], which the system forgets with the session at
    /// the latest.
    pub(crate) fn create_user_key() {
        let user = user_sid(&process_token().expect("token")).expect("user");
        let mut text = null_mut();
        // SAFETY: `user` is a valid identifier; `text` receives a block left
        // to the end of the process.
        let ok = unsafe { ConvertSidToStringSidW(user.as_ptr(), &raw mut text) };
        assert_ne!(ok, 0, "{}", last_error("identifier"));
        let mut sid = String::new();
        loop {
            // SAFETY: the block ends with a zero, where the loop stops.
            let unit = unsafe { text.read() };
            if unit == 0 {
                break;
            }
            sid.push(char::from(u8::try_from(unit).expect("identifier")));
            // SAFETY: the zero that ends the block is not reached yet.
            text = unsafe { text.add(1) };
        }
        let attributes = descriptor(&format!("D:P(A;;KA;;;{sid})(A;;KR;;;RC)"));
        let name = wide(USER_KEY);
        let mut key = null_mut();
        // SAFETY: `name` ends with a zero, `attributes` is complete; `key`
        // receives a handle left to the end of the process.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                name.as_ptr(),
                0,
                null(),
                REG_OPTION_VOLATILE,
                KEY_ALL_ACCESS,
                &raw const attributes,
                &raw mut key,
                null_mut(),
            )
        };
        assert_eq!(status, 0, "user key");
    }

    /// Removes [`USER_KEY`].
    pub(crate) fn remove_user_key() {
        let name = wide(USER_KEY);
        // SAFETY: `name` ends with a zero.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, name.as_ptr()) };
    }

    /// Whether [`USER_KEY`] opens.
    pub(crate) fn user_key_opens() -> bool {
        let name = wide(USER_KEY);
        let mut key = null_mut();
        // SAFETY: `name` ends with a zero; `key` receives a handle closed
        // right after.
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, name.as_ptr(), 0, KEY_READ, &raw mut key) };
        // SAFETY: a handle this function opened, or null, which is refused.
        unsafe { RegCloseKey(key) };
        status == 0
    }

    /// Probe: what a taken renderer would do to one that starts.
    #[expect(clippy::print_stdout, reason = "the probe reports on its output")]
    fn probe_token(thread: u32) {
        let _ = crate::harden();
        // SAFETY: no precondition; the handle is left to the end of the
        // process.
        let thread = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, thread) };
        println!("SONDE fil {}", !thread.is_null());
        for (name, access) in [("lecture", TOKEN_QUERY), ("reprise", TOKEN_IMPERSONATE)] {
            let mut token = null_mut();
            // SAFETY: `token` receives a handle left to the end of the
            // process; a null `thread` is refused by the system.
            let ok = unsafe { OpenThreadToken(thread, access, 1, &raw mut token) };
            println!("SONDE {name} {}", ok != 0);
        }
    }

    /// Probe: what a taken renderer would do to another process.
    #[expect(clippy::print_stdout, reason = "the probe reports on its output")]
    fn probe_process(process: u32) {
        let _ = crate::harden();
        for (name, access) in [
            ("existence", PROCESS_QUERY_LIMITED_INFORMATION),
            ("lecture", PROCESS_VM_READ),
            ("ecriture", PROCESS_VM_WRITE | PROCESS_VM_OPERATION),
            ("poignees", PROCESS_DUP_HANDLE),
        ] {
            // SAFETY: no precondition; the handle is left to the end of the
            // process.
            let handle = unsafe { OpenProcess(access, 0, process) };
            println!("SONDE {name} {}", !handle.is_null());
        }
    }

    /// Runs the probe `name` against a process confined by `policy`, which
    /// has not called [`harden`]: from a locked process, or from one outside
    /// the sandbox.
    fn attack(
        name: &str,
        policy: Policy,
        locked: bool,
        target: impl Fn(&Restricted) -> u32,
    ) -> String {
        let exe = std::env::current_exe().expect("test binary");
        let (mut victim, _stdin, _stdout) =
            spawn(&exe, &["--sonde", "attente"], policy).expect("victim");
        let target = target(&victim).to_string();
        let arguments = ["--sonde", name, &target];
        let mut thief = if locked {
            crate::spawn(&exe, &arguments, Policy::Locked)
        } else {
            crate::spawn_unsandboxed(&exe, &arguments)
        }
        .expect("thief");
        let mut found = String::new();
        thief.stdout.read_to_string(&mut found).expect("output");
        thief.process.wait();
        victim.kill();
        victim.wait();
        found
            .replace("SONDE ", "")
            .replace(['\r', '\n'], " ")
            .trim()
            .to_owned()
    }

    /// What `probe_token` finds on a locked process: thread opened, token
    /// queried, token taken.
    fn steal(locked: bool) -> String {
        attack("jeton", Policy::Locked, locked, |victim| victim.main_thread)
    }

    #[test]
    fn a_locked_process_cannot_take_the_token_of_one_that_starts() {
        // Control: the token is there, and the user may query it.
        assert_eq!(steal(false), "fil true lecture true reprise false");
        // Control: with the access lists the system gives, it is taken.
        OPEN_TO_SESSION.set(true);
        DEFAULT_ACCESS_LIST.set(true);
        assert_eq!(steal(true), "fil true lecture true reprise true");
        // The list of the token is enough to refuse it.
        DEFAULT_ACCESS_LIST.set(false);
        assert_eq!(steal(true), "fil true lecture false reprise false");
        // That of the thread refuses it before.
        OPEN_TO_SESSION.set(false);
        assert_eq!(steal(true), "fil false lecture false reprise false");
    }

    #[test]
    fn a_locked_process_cannot_open_another_process() {
        for policy in [Policy::Locked, Policy::Networked] {
            let read = |locked| attack("memoire", policy, locked, Restricted::id);
            // Control: outside the sandbox, the user opens it.
            assert_eq!(
                read(false),
                "existence true lecture true ecriture true poignees true",
                "{policy:?}"
            );
            // Control: with the access list the system gives, its memory is
            // read.
            OPEN_TO_SESSION.set(true);
            assert_eq!(
                read(true),
                "existence true lecture true ecriture false poignees false",
                "{policy:?}"
            );
            OPEN_TO_SESSION.set(false);
            assert_eq!(
                read(true),
                "existence false lecture false ecriture false poignees false",
                "{policy:?}"
            );
        }
    }

    /// Exit code of a system program linked to `user32`, once locked.
    fn windowed_program() -> Option<u32> {
        let program = Path::new(r"C:\Windows\System32\whoami.exe");
        let (mut child, stdin, mut stdout) = spawn(program, &[], Policy::Locked).expect("launch");
        drop(stdin);
        let _ = stdout.read_to_end(&mut Vec::new());
        child.wait();
        child.exit_code()
    }

    /// Creates a desktop open to every full token of the machine, but to
    /// none of the identifiers a locked token is restricted to.
    fn closed_desktop() -> Vec<u16> {
        let name = wide(&format!("rutilium-test-{}", std::process::id()));
        // Every access to authenticated users, at a low integrity.
        let attributes = descriptor("D:(A;;GA;;;AU)S:(ML;;NW;;;LW)");
        // SAFETY: `name` ends with a zero, `attributes` is complete. The
        // desktop lives as long as the handle, never closed here.
        let desktop = unsafe {
            CreateDesktopW(
                name.as_ptr(),
                null(),
                null(),
                0,
                GENERIC_ALL,
                &raw const attributes,
            )
        };
        assert!(!desktop.is_null(), "{}", last_error("desktop"));
        name
    }

    /// `STATUS_DLL_INIT_FAILED`.
    const LIBRARY_REFUSED: u32 = 0xC000_0142;

    #[test]
    fn a_locked_process_starts_where_the_desktop_is_refused() {
        let desktop = closed_desktop();
        DESKTOP.set(Some(desktop.clone()));
        // Control: without its starting token the process does not start.
        NO_STARTING_TOKEN.set(true);
        assert_eq!(windowed_program(), Some(LIBRARY_REFUSED));
        NO_STARTING_TOKEN.set(false);
        DESKTOP.set(Some(desktop));
        let code = windowed_program();
        assert!(
            code.is_some_and(|code| code < 0xC000_0000),
            "exit code {code:x?}"
        );
    }
}
